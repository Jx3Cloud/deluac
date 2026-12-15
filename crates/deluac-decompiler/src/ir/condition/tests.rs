use super::*;
use crate::bytecode::{Operation, Test};
use crate::func::Chunk;
use crate::ir::{Node, Stmt};
use crate::source::OptimizationLevel;
use crate::structure::ControlFlowGraph;
use anyhow::Result;
use deluac_vm::mlua::Lua;

fn final_test(body: &str) -> Result<Condition> {
  let bytes = Lua::new()
    .load(format!("local t, emit = ...\n{body}"))
    .into_function()?
    .dump(true);
  let chunk = Chunk::decode(&bytes)?;
  let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
  let mut lift = Lift::new(&main, OptimizationLevel::Roundtrip);
  lift.blocks = ControlFlowGraph::for_regions(&lift.graph);
  let (pc, register) = lift
    .graph
    .iter()
    .filter_map(|(pc, instruction)| match instruction.operation {
      Operation::Test(Test::Truth { register, .. }) => Some((pc, register)),
      _ => None,
    })
    .next_back()
    .unwrap();
  Ok(lift.condition(pc, Expr::Reg(register)))
}

fn field() -> Expr {
  Expr::Field(Box::new(Expr::Reg(0)), Box::new(Expr::K(0)))
}

#[test]
fn a_test_cannot_claim_a_bypassed_live_or_captured_write() -> Result<()> {
  let bypass = final_test("local v; if emit then v = t.ready end; if v then emit(t) end")?;
  assert!(bypass.setup().unwrap().is_empty());
  assert_eq!(bypass.prepared_inputs(), Registers::EMPTY);
  for body in [
    "local v = t.ready; if v then emit(v) end",
    "local v = t.ready; if v then emit(t) else emit(v) end",
    "local v; local function hold() return v end; v = t.ready; if v then emit(t) end; return hold",
  ] {
    let condition = final_test(body)?;
    assert!(!condition.setup().unwrap().is_empty(), "{body}");
    assert_eq!(condition.prepared_inputs(), Registers::EMPTY, "{body}");
  }
  Ok(())
}

#[test]
fn identical_expressions_keep_independent_allocation_evidence() -> Result<()> {
  let inner = final_test("local v = t; if t.ready then emit(v) end")?;
  let outer = final_test("if t.ready then emit(t) end")?;
  assert_eq!(inner.prepared_inputs(), slot(3));
  assert_eq!(outer.prepared_inputs(), slot(2));
  // The original register read still requires its binding until folded.
  assert_eq!(inner.temporary_base(), None);
  let inner = inner.map_expr(|_| field());
  let outer = outer.map_expr(|_| field());
  assert_eq!(inner, outer);
  assert_eq!(inner.temporary_base(), Some(3));
  assert_eq!(outer.temporary_base(), Some(2));
  let synthetic = Condition::synthetic(field());
  assert_eq!(synthetic.temporary_base(), None);
  assert_eq!(inner.clone().and(synthetic).temporary_base(), None);
  let next = outer.setup().cloned();
  let combined = inner.and(outer);
  assert_eq!(combined.term_setup(1, 2), next.as_ref());
  assert_eq!(combined.term_setup(1, 3), None);
  assert_eq!(combined.temporary_base(), None);
  let direct = final_test("if t then emit(t) end")?;
  assert!(direct.can_use_arm_frame());
  let conflict = direct.and(combined);
  assert_eq!(conflict.frame(), TestFrame::Unknown);
  assert!(!conflict.can_use_arm_frame());
  Ok(())
}

#[test]
fn later_terms_supply_the_frame_for_a_comparison_of_locals() -> Result<()> {
  let bytes = Lua::new()
    .load("return function(t, k, emit) if k == 3 and t.ready and t.other then emit(t) end end")
    .into_function()?
    .dump(true);
  let chunk = Chunk::decode(&bytes)?;
  let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
  let node = Node::lift(&main.children[0], OptimizationLevel::Roundtrip);
  let Some([Stmt::If(condition, ..)]) = node.body.as_deref() else {
    anyhow::bail!("expected a single compound condition");
  };
  assert_eq!(condition.prepared_inputs(), Registers::EMPTY);
  assert_eq!(condition.temporary_base(), Some(3));
  let first = condition.term_setup(0, 3).unwrap();
  let second = condition.term_setup(1, 3).unwrap();
  let third = condition.term_setup(2, 3).unwrap();
  assert!(first.is_empty());
  assert!(first.end < second.start && second.end < third.start);
  assert_eq!((second.len(), third.len()), (1, 1));
  Ok(())
}

#[test]
fn while_and_until_keep_their_own_test_operands() -> Result<()> {
  let bytes = Lua::new()
    .load(
      r#"
      return function(t, p, emit)
        while p and t.active do emit(t) end
        repeat
          local line = t.next
          emit(line)
        until line and t.done
      end
    "#,
    )
    .into_function()?
    .dump(true);
  let chunk = Chunk::decode(&bytes)?;
  let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
  let node = Node::lift(&main.children[0], OptimizationLevel::Roundtrip);
  let Some([Stmt::While(setup, header, ..), Stmt::Repeat(_, latch, ..)]) = node.body.as_deref()
  else {
    anyhow::bail!("expected separate pre-test and post-test loops");
  };
  assert!(setup.is_empty());
  assert_eq!(header.temporary_base(), Some(3));
  assert_eq!(latch.temporary_base(), Some(4));
  assert!(latch.reads().contains(3));
  let header_end = header.term_instructions(1, 2).unwrap().end;
  let latch_start = latch.term_instructions(0, 2).unwrap().start;
  assert!(header_end < latch_start);
  Ok(())
}

#[test]
fn constant_index_controls_whether_a_comparison_needs_a_register() -> Result<()> {
  let test = final_test("if t.ready then emit(t) end")?;
  for (index, base) in [(255, None), (256, Some(2))] {
    let test = test
      .clone()
      .map_expr(|_| binary("==", Expr::Reg(0), Expr::K(index)));
    assert_eq!(test.temporary_base(), base);
  }
  Ok(())
}
