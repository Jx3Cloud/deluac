use super::*;
use crate::bytecode::{Op, Operation};
use crate::func::Chunk;
use crate::ir::Node;
use crate::source::OptimizationLevel;
use crate::TestResult;
use deluac_vm::mlua::Lua;

fn store_inputs(body: &str) -> TestResult<Registers> {
  let bytes = Lua::new()
    .load(format!("return function(t) {body} end"))
    .into_function()?
    .dump(true);
  let chunk = Chunk::decode(&bytes)?;
  let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
  let lift = Lift::new(&main.children[0], OptimizationLevel::Roundtrip);
  let (pc, instruction) = lift
    .graph
    .iter()
    .find(|&(pc, _)| {
      matches!(
        lift.graph.lift(pc).map(|i| i.operation),
        Ok(Operation::Store(_))
      )
    })
    .unwrap();
  Ok(
    lift
      .write_origin(pc..instruction.end, instruction.flow.reads, None)
      .inputs,
  )
}

#[test]
fn a_live_or_captured_input_cannot_be_a_temporary() -> TestResult {
  assert_eq!(
    store_inputs("local v=t.x; t.y=v; return v,t")?,
    Registers::EMPTY
  );
  assert_eq!(
    store_inputs("local v=t.x; local function get() return v end; t.y=v; return t,get")?,
    Registers::EMPTY
  );
  assert_eq!(store_inputs("t.y=t.x; return t")?, slot(1));
  Ok(())
}

fn set(dst: usize, input: usize, range: Range<usize>) -> Stmt {
  Stmt::assign(vec![Expr::Reg(dst)], vec![Expr::Reg(input)]).with_write_origin(WriteOrigin {
    instructions: range,
    inputs: slot(input),
  })
}

#[test]
fn sharing_a_literal_keeps_disjoint_release_sites_until_regrouping() {
  let literal = |pc| {
    Stmt::assign(vec![Expr::Reg(2)], vec![Expr::Bool(true)]).with_write_origin(WriteOrigin {
      instructions: pc..pc + 1,
      inputs: Registers::EMPTY,
    })
  };
  let mut first = literal(5);
  let mut second = literal(10);
  second.share_store(&literal(18));
  first.share_store(&second);
  let Stmt::Set(mut targets, _) = first else {
    unreachable!()
  };
  assert_eq!(targets.range(), Some(&(5..6)));
  assert_eq!(targets.shared_stores, [10, 18]);
  targets.regroup().push(Expr::Reg(3));
  assert!(targets.shared_stores.is_empty());
}

#[test]
fn shared_instruction_and_repeated_assignment_are_distinct() {
  let pair = [set(2, 0, 5..6), set(3, 0, 5..6)];
  assert!(!copies_assignment(&pair));
  let branch = Stmt::If(
    Condition::synthetic(Expr::Reg(0)),
    Vec::from(pair),
    vec![set(3, 0, 5..6)],
  );
  assert!(copies_assignment(&[branch]));
}

#[test]
fn only_adjacent_operands_extend_the_instruction_range() {
  let words = [0, 1, 2, 3, 4, 5].map(|r| Word::abc(Op::Move, r, 0, 0));
  let mut write = set(0, 2, 4..5);
  write.absorb_write(&set(2, 3, 3..4));
  write.absorb_write(&set(3, 4, 1..2));
  assert_eq!(write, set(0, 2, 1..2));
  let Stmt::Set(mut targets, values) = write else {
    unreachable!()
  };
  assert_eq!(targets.instructions(&words), Some(&words[3..5]));
  assert_eq!(targets.instructions(&words[..4]), None);
  assert_eq!(targets.temporary_base(&values), None);
  assert_eq!(targets.temporary_base(&[Expr::Reg(1)]), Some(2));
  assert_eq!(targets.temporary_base(&[Expr::Reg(3)]), None);
  targets.regroup().push(Expr::Reg(1));
  assert!(targets.instructions(&words).is_none());
  assert_eq!(targets.temporary_base(&[Expr::Nil]), None);
}

#[test]
fn operand_setup_uses_the_first_write_even_when_a_comparison_needs_two_slots() -> TestResult {
  let bytes = Lua::new()
    .load("return function(x, y) return x.value == y.value end")
    .into_function()?
    .dump(true);
  let chunk = Chunk::decode(&bytes)?;
  let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
  let lift = Lift::new(&main.children[0], OptimizationLevel::Roundtrip);
  let layout = lift.evaluation_layout(&[], Registers::EMPTY);
  let mut comparison = set(2, 3, 2..3);
  comparison.absorb_write(&set(3, 1, 1..2));
  comparison.absorb_write(&set(2, 0, 0..1));
  let Stmt::Set(mut to, _) = comparison else {
    unreachable!()
  };
  assert_eq!(to.first_operand_slot(layout), Some(2));
  assert_eq!(to.first_operand_slot(EvaluationLayout::default()), None);
  to.regroup();
  assert_eq!(to.first_operand_slot(layout), None);
  Ok(())
}

#[test]
fn exits_only_absorb_their_own_producers() {
  use crate::ir::ReturnSite;
  let returned = |site| Stmt::Return {
    site,
    values: vec![Expr::Reg(2)],
  };
  let mut first = returned(Some(ReturnSite::at(2, 3)));
  let mut second = returned(Some(ReturnSite::at(2, 7)));
  let mut synthetic = returned(None);
  for exit in [&mut first, &mut second, &mut synthetic] {
    exit.absorb_write(&set(2, 0, 1..3));
  }
  assert_eq!(first, second);
  let code = [0, 1, 2, 3, 4, 5, 6, 7].map(|r| Word::abc(Op::Move, r, 0, 0));
  let range = |exit: &Stmt| match exit {
    Stmt::Return {
      site: Some(site), ..
    } => site.instructions(&code),
    _ => None,
  };
  assert_eq!(range(&first), Some(&code[1..4]));
  assert_eq!(range(&second), Some(&code[7..]));
  assert_eq!(range(&synthetic), None);
}

#[test]
fn two_return_sites_keep_their_own_call_and_fallback() -> TestResult {
  let bytes = Lua::new()
    .load(
      "return function(flag, read, backup)
        if flag then return (read() or backup()) + 3 end
        return (read() or backup()) + 4
      end",
    )
    .into_function()?
    .dump(true);
  let chunk = Chunk::decode(&bytes)?;
  let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
  let node = Node::lift(&main.children[0], OptimizationLevel::Roundtrip);
  let Some([Stmt::If(_, yes, _), second]) = node.body.as_deref() else {
    panic!("expected two exits, got {:?}", node.body);
  };
  let mut previous = 0;
  for exit in [&yes[0], second] {
    let Stmt::Return {
      site: Some(site), ..
    } = exit
    else {
      panic!("expected a bytecode-backed return");
    };
    assert_eq!(site.base, 3);
    assert!(site.instructions.start >= previous);
    previous = site.instructions.end;
    let ops: Vec<_> = site
      .instructions(&node.f.code)
      .unwrap()
      .iter()
      .map(|word| word.op)
      .collect();
    assert_eq!(
      ops,
      [
        Op::Move,
        Op::Call,
        Op::Test,
        Op::Jmp,
        Op::Move,
        Op::Call,
        Op::Arithmetic(crate::bytecode::Arithmetic::Add),
        Op::Return
      ]
    );
  }
  Ok(())
}

#[test]
fn surviving_receiver_and_key_reads_keep_their_bindings() {
  for (table, key) in [(2, 1), (0, 2), (0, 3)] {
    let target = Expr::Field(Box::new(Expr::Reg(table)), Box::new(Expr::Reg(key)));
    let write = Stmt::assign(vec![target], vec![Expr::Nil]).with_write_origin(WriteOrigin {
      instructions: 0..1,
      inputs: slot(2),
    });
    let Stmt::Set(targets, values) = write else {
      unreachable!()
    };
    assert_eq!(targets.temporary_base(&values), None);
  }
}

#[test]
fn repeated_stores_preserve_independent_frames_through_folding() -> TestResult {
  let bytes = Lua::new()
    .load(
      "return function(t, emit, k)
      do local v=t.item; t.x=t.y or k; emit(v) end
      t.x=t.y or k
    end",
    )
    .into_function()?
    .dump(true);
  let chunk = Chunk::decode(&bytes)?;
  let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
  let node = Node::lift(&main.children[0], OptimizationLevel::Roundtrip);
  let Some([Stmt::Locals(_, inner, _), outer]) = node.body.as_deref() else {
    panic!("expected the first assignment inside a recovered scope");
  };
  let frame = |stmt: &Stmt| {
    let Stmt::Set(targets, values) = stmt else {
      return None;
    };
    Some((targets.temporary_base(values)?, targets.range()?.clone()))
  };
  let first = &inner[1];
  let (Stmt::Set(left, _), Stmt::Set(right, _)) = (first, outer) else {
    unreachable!()
  };
  assert_eq!(left, right);
  let (a, before) = frame(first).unwrap();
  let (b, after) = frame(outer).unwrap();
  assert_eq!((a, b), (4, 3));
  assert!(before.end <= after.start);
  for span in [before, after] {
    let opcodes: Vec<_> = node.f.code[span].iter().map(|word| word.op).collect();
    assert_eq!(
      opcodes,
      [Op::GetTable, Op::Test, Op::Jmp, Op::Move, Op::SetTable]
    );
  }
  Ok(())
}

#[test]
fn large_constructors_keep_literals_after_the_rk_window_fills() -> TestResult {
  let mut fields = String::new();
  for i in 0..300 {
    let value = match i % 3 {
      0 => "nil".to_owned(),
      1 => "false".to_owned(),
      _ => format!("'value{i}'"),
    };
    fields.push_str(&format!("key{i} = {value}, "));
  }
  let bytes = Lua::new()
    .load(format!(
      "return function(f, t) f() local item = t.x return {{ {fields} }}, t.y end"
    ))
    .into_function()?
    .dump(true);
  let chunk = Chunk::decode(&bytes)?;
  let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
  let node = Node::lift(&main.children[0], OptimizationLevel::Readable);
  let Some(Stmt::Return { values, .. }) = node.body.as_deref().and_then(|body| body.last()) else {
    panic!("expected a direct return");
  };
  assert!(
    matches!(values.as_slice(), [Expr::Table { fields, .. }, Expr::Field(..)] if fields.len() == 300)
  );
  Ok(())
}
