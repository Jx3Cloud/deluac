//! Partition decoded instructions into ordered blocks and standalone transfers.

use super::super::{local_layout::AnalyzeIteratorLocals, Lift};
use crate::bytecode::{BlockInstruction, Exit, GraphInstruction, Operand, Operation, Store};
use crate::pass::Analyze;
use crate::registers::{slot, Registers};

#[derive(Clone, Copy)]
pub(super) struct ScheduledInstruction<'code> {
  pub instruction: BlockInstruction<'code>,
  pub structured_operands: bool,
  pub operand_setup: bool,
  pub iterator_continuation: Option<usize>,
}

pub(super) enum Group<'code> {
  Linear(Vec<ScheduledInstruction<'code>>),
  Transfer(ScheduledInstruction<'code>),
}

#[derive(Clone, Copy)]
struct Position {
  group: usize,
  offset: usize,
  loop_entry: bool,
  record_store: bool,
}

pub(in crate::ir) struct LoweringSchedule<'code> {
  positions: Vec<Option<Position>>,
  groups: Vec<Group<'code>>,
}

impl<'code> LoweringSchedule<'code> {
  pub(in crate::ir) fn may_initialize_record(&self, pc: usize) -> bool {
    self
      .positions
      .get(pc)
      .and_then(Option::as_ref)
      .is_some_and(|position| position.record_store)
  }

  pub(super) fn group_at(&self, pc: usize) -> Option<(&Group<'code>, usize, bool)> {
    let position = self.positions.get(pc)?.as_ref()?;
    Some((
      &self.groups[position.group],
      position.offset,
      position.loop_entry,
    ))
  }
}

// NEWTABLE's record count is an upper bound. Carry it through a
// straight-line run so large or nested constructors do not require
// searching back through every earlier field for each store.
struct PendingRecords {
  active: Registers,
  remaining: [u64; 256],
}

impl PendingRecords {
  fn advance(&mut self, step: &GraphInstruction, boundary: bool) -> bool {
    if boundary {
      self.active = Registers::EMPTY;
    }
    let mut used = step.flow.reads | step.possible_writes();
    let mut field = false;
    match step.operation {
      Operation::NewTable {
        target,
        record_capacity,
      } if record_capacity > 0 => {
        self.remaining[target] = record_capacity;
        self.active |= slot(target);
        used &= !slot(target);
      }
      Operation::Store(Store::Field { table, key, value })
        if self.active.contains(table)
          && key != Operand::Register(table)
          && value != Operand::Register(table) =>
      {
        field = true;
        self.remaining[table] -= 1;
        if self.remaining[table] > 0 {
          used &= !slot(table);
        }
      }
      Operation::List(batch) => used &= !slot(batch.table),
      _ => {}
    }
    // An overwritten register or a table read outside its constructor
    // no longer owns an outstanding record count.
    self.active &= !used;
    field
  }
}

pub(super) struct AnalyzeLoweringSchedule;

impl<'code> Analyze<&Lift<'code>> for AnalyzeLoweringSchedule {
  type Facts = LoweringSchedule<'code>;

  fn analyze(&self, lift: &Lift<'code>) -> Self::Facts {
    let starts = lift.graph.block_boundaries();
    let iterator_locals = AnalyzeIteratorLocals.analyze((lift, &starts));
    let heads = lift.loop_headers();
    let mut groups = Vec::new();
    let mut positions = vec![None; lift.f.code.len()];
    let mut records = PendingRecords {
      active: Registers::EMPTY,
      remaining: [0; 256],
    };
    for (pc, step) in lift.graph.iter() {
      let Ok(instruction) = lift.graph.lift(pc) else {
        continue;
      };
      let loop_entry = heads.contains_key(&pc) || lift.loop_regions.contains_key(&pc);
      let boundary = loop_entry || starts.contains(&pc);
      let record_store = records.advance(step, boundary);
      let entry = ScheduledInstruction {
        instruction,
        structured_operands: instruction
          .has_structured_operands(lift.f.signature, lift.f.constants.len()),
        iterator_continuation: iterator_locals.get(&pc).copied(),
        operand_setup: matches!(
          instruction.operation,
          Operation::Load { .. }
            | Operation::Clear { .. }
            | Operation::Store(_)
            | Operation::Method { .. }
            | Operation::NewTable { .. }
            | Operation::Call { .. }
            | Operation::Closure { .. }
            | Operation::Vararg(_)
        ),
      };
      // A for header belongs to the whole loop pass. Its raw instruction
      // cannot be lowered in isolation, so keep it as a scheduling boundary.
      if instruction.exit != Exit::Next || !entry.structured_operands {
        positions[pc] = Some(Position {
          group: groups.len(),
          offset: 0,
          loop_entry,
          record_store,
        });
        groups.push(Group::Transfer(entry));
        continue;
      }
      let group_index = groups.len();
      if !boundary {
        if let Some(Group::Linear(run)) = groups.last_mut() {
          if run
            .last()
            .is_some_and(|previous| previous.instruction.end == pc)
          {
            positions[pc] = Some(Position {
              group: group_index - 1,
              offset: run.len(),
              loop_entry,
              record_store,
            });
            run.push(entry);
            continue;
          }
        }
      }
      positions[pc] = Some(Position {
        group: groups.len(),
        offset: 0,
        loop_entry,
        record_store,
      });
      groups.push(Group::Linear(vec![entry]));
    }
    LoweringSchedule { positions, groups }
  }
}

#[cfg(all(test, feature = "lua51"))]
mod tests {
  use super::super::{LowerRegion, RegionInput};
  use super::*;
  use crate::func::Chunk;
  use crate::ir::{Expr, Stmt};
  use crate::pass::Transform;
  use crate::source::OptimizationLevel;
  use crate::structure::{AnalyzeLoopRegions, ControlFlowGraph};
  use anyhow::{Context, Result};
  use deluac_vm::mlua::Lua;
  use std::rc::Rc;

  #[test]
  fn nested_list_batches_preserve_the_outer_record_count() -> Result<()> {
    let numbers = (0..263)
      .map(|n| n.to_string())
      .collect::<Vec<_>>()
      .join(",");
    let source = format!(
      "local t = {{numbers = {{{numbers}}}, ready = true, done = false}}; t.more = 1; return t"
    );
    let bytes = Lua::new().load(source).into_function()?.dump(true);
    let chunk = Chunk::decode(&bytes)?;
    let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
    let lift = Lift::new(&main, OptimizationLevel::Roundtrip);
    let schedule = AnalyzeLoweringSchedule.analyze(&lift);
    let fields = lift
      .graph
      .iter()
      .filter(|(_, step)| matches!(step.operation, Operation::Store(Store::Field { .. })))
      .map(|(pc, _)| schedule.may_initialize_record(pc))
      .collect::<Vec<_>>();
    assert_eq!(fields, [true, true, true, false]);
    Ok(())
  }

  #[test]
  fn bounded_lowering_can_resume_inside_a_linear_run() -> Result<()> {
    let bytes = Lua::new()
      .load("local a, b, c = 1, 2, 3; return a + b + c")
      .into_function()?
      .dump(true);
    let chunk = Chunk::decode(&bytes)?;
    let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
    let mut lift = Lift::new(&main, OptimizationLevel::Roundtrip);
    let first = LowerRegion
      .apply(RegionInput {
        lift: &mut lift,
        start: 0,
        end: 1,
        depth: 0,
        loop_exit: None,
      })
      .context("missing first assignment")?;
    assert_eq!(first.continuation, 1);
    let schedule = Rc::clone(lift.lowering.get().context("missing function schedule")?);
    assert!(matches!(
      schedule.group_at(1),
      Some((Group::Linear(_), 1, false))
    ));
    let nested = LowerRegion
      .apply(RegionInput {
        lift: &mut lift,
        start: first.continuation,
        end: 3,
        depth: 1,
        loop_exit: None,
      })
      .context("missing bounded assignments")?;
    assert_eq!(nested.continuation, 3);
    let [Stmt::Set(b, _), Stmt::Set(c, _)] = nested.statements.as_slice() else {
      anyhow::bail!("expected the two assignments inside the requested range");
    };
    assert!(matches!(b.as_slice(), [Expr::Reg(1)]));
    assert!(matches!(c.as_slice(), [Expr::Reg(2)]));
    assert!(Rc::ptr_eq(lift.lowering.get().unwrap(), &schedule));
    Ok(())
  }

  #[test]
  fn schedule_reserves_for_preparation_for_the_loop_pass() -> Result<()> {
    let bytes = Lua::new()
      .load("local sum = 0; for i = 1, 3 do sum = sum + i end; return sum")
      .into_function()?
      .dump(true);
    let chunk = Chunk::decode(&bytes)?;
    let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
    let mut lift = Lift::new(&main, OptimizationLevel::Roundtrip);
    let cfg = ControlFlowGraph::build(&lift.graph).context("missing block graph")?;
    lift.loop_regions = AnalyzeLoopRegions.analyze(&cfg);
    let schedule = AnalyzeLoweringSchedule.analyze(&lift);
    let prepare = lift
      .graph
      .iter()
      .find_map(|(pc, _)| {
        matches!(
          lift.graph.lift(pc).ok()?.operation,
          Operation::ForPrepare(_)
        )
        .then_some(pc)
      })
      .context("missing for preparation")?;
    let (Group::Transfer(entry), 0, true) =
      schedule.group_at(prepare).context("missing loop entry")?
    else {
      anyhow::bail!("the loop pass should claim the control boundary");
    };
    assert!(!entry.structured_operands);
    let (Group::Linear(setup), 0, false) = schedule.group_at(0).context("missing setup block")?
    else {
      anyhow::bail!("the setup should have its own linear block");
    };
    assert!(setup.len() > 1);
    assert_eq!(setup.last().unwrap().instruction.end, prepare);
    Ok(())
  }

  #[test]
  fn schedule_does_not_enqueue_a_setlist_payload_as_a_transfer() -> Result<()> {
    let bytes = Lua::new().load("return {1, 2}").into_function()?.dump(true);
    let mut chunk = Chunk::decode(&bytes)?;
    let list = chunk
      .main
      .code
      .iter()
      .position(|word| word & 63 == 34)
      .context("missing list write")?;
    chunk.main.code[list] &= !(511 << 14);
    chunk.main.code.insert(list + 1, 22);
    let main = crate::bytecode::NormalizedPrototype::from_chunk(&chunk)?;
    let lift = Lift::new(&main, OptimizationLevel::Roundtrip);
    let schedule = AnalyzeLoweringSchedule.analyze(&lift);
    let (Group::Linear(run), offset, _) = schedule.group_at(list).context("missing list write")?
    else {
      anyhow::bail!("the list write should stay in a linear block");
    };
    assert_eq!(run[offset].instruction.end, list + 2);
    assert!(schedule.group_at(list + 1).is_none());
    assert!(matches!(
      schedule.group_at(list + 2),
      Some((Group::Transfer(_), 0, false))
    ));
    Ok(())
  }
}
