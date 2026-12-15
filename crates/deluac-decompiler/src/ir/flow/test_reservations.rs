//! Which tested slots can stay reserved until the next allocation?
//! This is a layout constraint. A reserved slot can be dead as a value.
use super::Lift;
use crate::bytecode::Operation;
use crate::pass::Analyze;
use crate::registers::{slot, Registers};

#[derive(Debug, Default)]
pub(in crate::ir) struct TestReservations(Vec<(usize, Registers)>);

impl TestReservations {
  pub fn at(&self, test: usize) -> Registers {
    self
      .0
      .binary_search_by_key(&test, |&(pc, _)| pc)
      .map_or(Registers::EMPTY, |index| self.0[index].1)
  }
}

pub(in crate::ir) struct AnalyzeTestReservations;

impl Analyze<&Lift<'_>> for AnalyzeTestReservations {
  type Facts = TestReservations;

  fn analyze(&self, lift: &Lift<'_>) -> Self::Facts {
    let mut tests = Vec::new();
    let mut before = vec![Registers::EMPTY; lift.f.code.len()];
    // Ignore back edges. An allocation on the next iteration cannot
    // establish the lifetime of a local on the current iteration.
    for (pc, instruction) in lift.graph.iter().rev() {
      let mut after = Registers::EMPTY;
      for &(next, writes) in instruction.flow.successors.iter().flatten() {
        if next > pc {
          if let Some(&slots) = before.get(next) {
            after |= slots & !writes;
          }
        }
      }
      // A write starting at r can reserve r-1. It supersedes any
      // evidence further down this path for slots at or below r.
      let allocation = |base: usize| (after & !Registers::below(base + 1)) | preceding_slot(base);
      before[pc] = match instruction.operation {
        Operation::Test(_) => {
          if after != Registers::EMPTY && lift.plain_jump_target(instruction.end).is_some() {
            tests.push((pc, after));
          }
          after
        }
        Operation::Load { destination, .. } | Operation::Method { destination, .. } => {
          allocation(destination)
        }
        Operation::Clear { first, .. } => allocation(first),
        Operation::Closure { target, .. } | Operation::NewTable { target, .. } => {
          allocation(target)
        }
        Operation::Vararg(values) => allocation(values.first),
        // A call consumes the rest of its operand frame, including any
        // extra arguments. No later evidence crosses that frame.
        Operation::Call { callee, .. } => preceding_slot(callee),
        Operation::Jump
        | Operation::Store(_)
        | Operation::ToClose(_)
        | Operation::CheckGlobal(..) => after,
        Operation::Close(base) => after & Registers::below(base),
        Operation::List(batch) => after & Registers::below(batch.table + 1),
        Operation::TestSet(_)
        | Operation::TailCall { .. }
        | Operation::Return(_)
        | Operation::ForStep(_)
        | Operation::ForPrepare(_)
        | Operation::IteratorStep { .. } => Registers::EMPTY,
      };
    }
    tests.reverse();
    TestReservations(tests)
  }
}

fn preceding_slot(first: usize) -> Registers {
  first.checked_sub(1).map_or(Registers::EMPTY, slot)
}

#[cfg(all(test, feature = "lua51"))]
mod tests {
  use super::*;
  use crate::func::Chunk;
  use crate::source::OptimizationLevel;
  use anyhow::{Context, Result};
  use deluac_vm::mlua::Lua;

  // Three parameters, then the local at slot three. Calling emit with
  // the local still in scope starts a new frame in slot four.
  fn at_first_test(body: &str) -> Result<Registers> {
    let bytes = Lua::new()
      .load(format!(
        "return function(t,emit,p) local r=t.item; {body} end"
      ))
      .into_function()?
      .dump(true);
    let chunk = Chunk::decode(&bytes)?;
    let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
    let lift = Lift::new(&main.children[0], OptimizationLevel::Roundtrip);
    let (pc, _) = lift
      .graph
      .iter()
      .find(|(_, instruction)| matches!(instruction.operation, Operation::Test(_)))
      .context("expected a test")?;
    Ok(AnalyzeTestReservations.analyze(&lift).at(pc))
  }

  #[test]
  fn a_reservation_can_follow_a_long_path_on_either_arm() -> Result<()> {
    let stores = "t.field=p; ".repeat(80);
    for body in [
      format!("if r then {stores} emit(p) end"),
      format!("if r then r=nil else {stores} emit(p) end"),
      format!("if r then {stores} if p then emit(p) end end"),
    ] {
      assert!(at_first_test(&body)?.contains(3));
    }
    Ok(())
  }

  #[test]
  fn staging_a_parallel_assignment_precedes_the_overwrite() -> Result<()> {
    // Lua prepares the first nil above r and then overwrites r.
    // Two consecutive assignments use one LOADNIL spanning both slots.
    assert!(at_first_test("if r then p,r=nil,nil; emit(p) end")?.contains(3));
    assert!(!at_first_test("if r then p=nil; r=nil; emit(p) end")?.contains(3));
    Ok(())
  }

  #[test]
  fn newer_writes_and_loop_back_edges_stop_the_search() -> Result<()> {
    for body in [
      "if r then r=nil; emit(p) end",
      "while true do emit(p); if r then return end end",
      "if r then r=function() return p end; emit(p) end",
    ] {
      assert!(!at_first_test(body)?.contains(3), "{body}");
    }
    Ok(())
  }
}
