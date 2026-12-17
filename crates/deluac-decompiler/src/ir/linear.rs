//! Lift instructions that compute values or write to a destination.
use super::assignments::AnalyzeStoredValueOrder;
use super::local_layout::{
  AnalyzeArithmeticOperandBinding, AnalyzeFieldReceiver, AnalyzeStoredBinding,
  AnalyzeStoredFieldKey,
};
use super::lowering::RegionBounds;
use super::{binary, retain_local_operand, Expr, Lift, Stmt, UnaryOp};
use crate::bytecode::{Arithmetic, Op, Operand, Operation, RegisterValue, Store, Unary};
use crate::func::Constant;
use crate::pass::Analyze;
use crate::registers::{range, Registers};
use crate::source::OptimizationLevel;
use Expr::{Reg, K};

// Bound both the forward search for an indexed store and the reverse
// lookup of its saved receiver during lowering.
const STORE_WINDOW: usize = 128;

pub(super) fn field(t: Expr, k: Expr) -> Expr {
  Expr::Field(Box::new(t), Box::new(k))
}

// A forward declaration can hold a function that is copied into
// another local. Lua 5.2 and 5.3 first copy the new closure
// down from the next slot. Both writes belong to the original binding.
fn forwarded_closure(prefix: &[Stmt], source: usize) -> bool {
  let (allocation, prefix) = match prefix {
    [prefix @ .., Stmt::Set(to, from)]
      if matches!((to.as_slice(), from.as_slice()),
        ([Reg(dst)], [Reg(src)]) if *dst == source && *src == source + 1) =>
    {
      (source + 1, prefix)
    }
    _ => (source, prefix),
  };
  let [.., Stmt::Set(to, from), closure] = prefix else {
    return false;
  };
  closure.closure_initializer() == Some(allocation)
    && matches!((to.as_slice(), from.as_slice()),
      ([Reg(dst)], [Expr::RetainedInitializer(value)])
        if *dst == source && matches!(value.as_ref(), Expr::Nil))
}

enum FieldArithmetic {
  Temporaries,
  ResultLocal,
}

impl Lift<'_> {
  pub(super) fn lift_register_load(
    &self,
    destination: usize,
    value: RegisterValue,
    prefix: &[Stmt],
    pc: usize,
    bounds: &RegionBounds,
  ) -> Option<Stmt> {
    let value = match value {
      RegisterValue::Copy(source) => {
        // The constructor allocates its table before evaluating list
        // fields. A copy from below that slot reads an enclosing local.
        let list_temporary = source < destination
          && self
            .list_batch_for_copy(pc, destination)
            .is_some_and(|batch| {
              self.optimization != OptimizationLevel::Roundtrip || source >= batch.table
            });
        // A field fallback can finish in a temporary before the arm
        // copies it out. Keep that slot so the test stays in place.
        let staged_choice = self.optimization == OptimizationLevel::Roundtrip
          && destination < source
          && pc + 1 == bounds.end
          && pc >= bounds.start + 4
          && matches!(self.ins(pc - 4), Some((Op::GetTable, into, ..)) if into == source)
          && matches!(self.ins(pc - 3), Some((Op::Test, tested, _, 1, _)) if tested == source)
          && self.plain_jump_target(pc - 2) == Some(pc)
          && matches!(self.ins(pc - 1), Some((Op::LoadK, into, ..)) if into == source)
          && !self.has_external_entry(pc - 4, pc + 1);
        let staged_negation = self.optimization == OptimizationLevel::Roundtrip
          && destination < source
          && matches!(pc.checked_sub(1).and_then(|at| self.ins(at)),
            Some((Op::Not, into, from, ..)) if into == source && from == destination)
          && matches!(self.ins(pc + 1), Some((Op::ForLoop, controls, ..)) if controls > source)
          && !self.has_external_entry(pc.saturating_sub(1), pc + 1);
        // A compiler that can write CLOSURE directly into a local
        // needs a separate MOVE only when it also bound the source.
        let staged_closure = self.optimization == OptimizationLevel::Roundtrip
          && destination < source
          && (forwarded_closure(prefix, source)
            || self.f.compiler.closure_target == crate::dialect::ClosureTarget::Direct
              && prefix.last().and_then(Stmt::closure_initializer) == Some(source));
        if staged_choice
          || staged_negation
          || staged_closure
          || destination < source && self.retains_copied_result(pc, source, bounds)
        {
          Expr::RetainedLocal(source)
        } else if list_temporary {
          Reg(source)
        } else {
          retain_local_operand(source, destination)
        }
      }
      RegisterValue::Constant(index) => K(index),
      RegisterValue::Boolean(value) if self.literal_boolean_arm(pc, bounds) => {
        Expr::RetainedInitializer(Box::new(Expr::Bool(value)))
      }
      RegisterValue::Boolean(value) => Expr::Bool(value),
      RegisterValue::Upvalue(index)
        if self.delayed_table_read(pc, bounds.start, bounds.end, destination) =>
      {
        Expr::TableUpvalue(index)
      }
      RegisterValue::Upvalue(index) => Expr::Up(index),
      RegisterValue::UpvalueField { index, key } => field(
        Expr::TableUpvalue(index),
        retain_local_operand(key.encoded(), destination),
      ),
      RegisterValue::Global(index) => Expr::Global(index),
      RegisterValue::Field { table, key } => self.load_field(pc, bounds, destination, table, key),
      RegisterValue::Arithmetic {
        operator,
        left,
        right,
      } => self.arithmetic_operand(pc, bounds, destination, operator, left, right),
      RegisterValue::Unary { operator, register } => {
        let operator = match operator {
          Unary::Minus => UnaryOp::Minus,
          Unary::BitNot => UnaryOp::BitNot,
          // A following TEST can consume a syntax-level NOT. Preserve
          // the write until the readable pass knows if it is observable.
          Unary::Not
            if self.optimization == OptimizationLevel::Roundtrip
              || self.graph.at(pc + 1).is_some_and(|s| {
                matches!(s.operation, Operation::Test(_)) && s.flow.reads.contains(destination)
              }) =>
          {
            UnaryOp::MaterializedNot
          }
          Unary::Not => UnaryOp::Not,
          Unary::Length => UnaryOp::Length,
        };
        // The length result can go into an outer local while its
        // short-circuit operand still reserves a slot.
        let stored = self.optimization == OptimizationLevel::Roundtrip
          && operator == UnaryOp::Length
          && destination < register
          && self.graph.value_destination(pc + 1) == Some(register + 1)
          && pc >= bounds.start + 3
          && self.reads_guard_result(pc, register);
        Expr::Unary(
          operator,
          Box::new(
            if destination == register + 1
              && pc > bounds.start
              && self.graph.value_destination(pc - 1) == Some(register)
              && self.indexed_store_base(pc, bounds.end) == Some(register)
            {
              Reg(register)
            } else if stored {
              Expr::RetainedLocal(register)
            } else {
              retain_local_operand(register, destination)
            },
          ),
        )
      }
      RegisterValue::Concat { first, last } if first < last => {
        (first..last).rev().fold(Reg(last), |right, register| {
          if register == first
            && (self.optimization == OptimizationLevel::Roundtrip || destination == first)
          {
            Expr::Binary("..", Box::new(Reg(register)), Box::new(right), Some(first))
          } else {
            binary("..", Reg(register), right)
          }
        })
      }
      RegisterValue::Concat { .. } => return None,
    };
    Some(self.track_write(pc, Stmt::assign(vec![Reg(destination)], vec![value])))
  }

  fn reads_guard_result(&self, pc: usize, register: usize) -> bool {
    pc.checked_sub(3).is_some_and(|test| {
      matches!(self.ins(test), Some((Op::Test, slot, _, 1, _)) if slot == register)
        && self.plain_jump_target(test + 1) == Some(pc)
        && self.graph.value_destination(pc - 1) == Some(register)
    })
  }

  fn literal_boolean_arm(&self, pc: usize, bounds: &RegionBounds) -> bool {
    // A single LOADBOOL can be an explicit arm assignment. Skip the
    // adjacent LOADBOOL pair used to turn a comparison into a value.
    if self.optimization != OptimizationLevel::Roundtrip
      || pc != bounds.start
      || pc + 1 != bounds.end
      || !matches!(self.ins(pc), Some((Op::LoadBool, _, _, 0, _)))
      || matches!(
        pc.checked_sub(1).and_then(|prev| self.ins(prev)),
        Some((Op::LoadBool, _, _, 1, _))
      )
    {
      return false;
    }
    // Require a jump over the other arm. A test followed by its jump
    // can also skip a single assignment in an if without an else.
    self
      .plain_jump_target(pc + 1)
      .is_some_and(|end| end > pc + 2)
      || pc.checked_sub(2).is_some_and(|previous| {
        !matches!(
          self.ins(previous),
          Some((
            Op::Eq | Op::Lt | Op::Le | Op::Test | Op::TestSet | Op::TForLoop,
            ..
          ))
        ) && self.plain_jump_target(pc - 1) == Some(pc + 1)
      })
  }

  // A relocatable key can be emitted before its upvalue table. In
  // that case both registers belong to the same operand frame.
  pub(super) fn indexed_store_base(&self, start: usize, end: usize) -> Option<usize> {
    let (Op::GetUpval, table, ..) = self.ins(start + 1)? else {
      return None;
    };
    self
      .delayed_table_read(start + 1, start, end, table)
      .then_some(table)
  }

  // A relocatable key occupies the slot above the delayed table read.
  // Calls already own a result slot, so the table comes after the key.
  // Both differ from (table)[key], which reads the upvalue first.
  pub(super) fn delayed_table_read(
    &self,
    pc: usize,
    start: usize,
    end: usize,
    table: usize,
  ) -> bool {
    if !self.f.compiler.computed_upvalue_keys || pc <= start || table < self.f.incoming_registers()
    {
      return false;
    }
    let Some(prepared) = self.graph.value_destination(pc - 1) else {
      return false;
    };
    // A call can build its key below the receiver. CONCAT also uses
    // that layout, but a named key can occupy the same slot. Require
    // evidence from a bare return or the lexical order of the upvalues.
    let key_below = prepared + 1 == table
      && match self.ins(pc - 1) {
        Some((Op::Call | Op::Vararg, ..)) => true,
        Some((Op::Concat, ..)) => {
          self.bare_return_base(pc + 2) == Some(prepared) || self.receiver_precedes_key(start, pc)
        }
        _ => false,
      };
    if prepared != table + 1 && !key_below {
      return false;
    }
    let mut at = pc + 1;
    let mut furthest = at;
    let limit = end.min(pc + STORE_WINDOW);
    while at < limit {
      let Some(step) = self.graph.at(at) else {
        return false;
      };
      if let crate::bytecode::Operation::Store(Store::Field {
        table: object,
        key: Operand::Register(key),
        value,
      }) = step.operation
      {
        if object == table {
          return at >= furthest
            && key == prepared
            && value != Operand::Register(table)
            && !(self.live_at(step.end) | self.captured_at(pc)).contains(table)
            && !self.has_external_entry(pc - 1, step.end);
        }
        // Inner constructors and later parallel targets finish their
        // own stores above the saved address before this one.
        if object <= table.max(prepared) || step.flow.reads.contains(prepared) {
          return false;
        }
      }
      if (step.flow.reads | step.possible_writes()).contains(table)
        || step.possible_writes().contains(prepared)
      {
        return false;
      }
      // The RHS can be a short-circuit expression. Every path must
      // converge at or before the store, without re-entering the setup.
      if step.flow.successors[0].is_none() {
        return false;
      }
      for (next, _) in step.flow.successors.into_iter().flatten() {
        if next <= at || next >= limit {
          return false;
        }
        furthest = furthest.max(next);
      }
      at = step.end;
    }
    false
  }

  // For t[a .. b] the parser resolves t first, even though the VM
  // reads it after the key. A later capture first read inside the key
  // distinguishes this from declaring a local key before using t.
  fn receiver_precedes_key(&self, start: usize, pc: usize) -> bool {
    let Some((Op::GetUpval, _, index, ..)) = self.ins(pc) else {
      return false;
    };
    let refs = &self.first_references().upvalues;
    refs.get(index) == Some(&pc) && refs[index + 1..].iter().any(|at| (start..pc).contains(at))
  }

  fn load_field(&self, pc: usize, bounds: &RegionBounds, a: usize, b: usize, key: Operand) -> Expr {
    let receiver = AnalyzeFieldReceiver {
      start: bounds.start,
      pc,
      end: bounds.end,
    };
    // A computed key can read either operand out of the slot
    // reserved for the upvalue receiver loaded immediately afterwards.
    let key_input = a.checked_sub(1).filter(|&r| {
      pc > bounds.start
        && self.graph.value_destination(pc - 1) == Some(r)
        && self.indexed_store_base(pc, bounds.end) == Some(r)
    });
    let table = if key_input == Some(b) {
      Reg(b)
    } else if receiver.analyze((self, a, b)) {
      Expr::RetainedLocal(b)
    } else {
      retain_local_operand(b, a)
    };
    let key = match key {
      Operand::Register(slot) if key_input == Some(slot) => Reg(slot),
      Operand::Register(slot)
        if a < slot && b < slot && self.call_key_reserves_slot(pc, bounds.end, slot) =>
      {
        Expr::RetainedLocal(slot)
      }
      _ => retain_local_operand(key.encoded(), a),
    };
    field(table, key)
  }

  pub(super) fn lift_store(
    &self,
    store: Store,
    pc: usize,
    bounds: &RegionBounds,
    body: &[Stmt],
    value_start: Option<usize>,
  ) -> Stmt {
    let RegionBounds { start, end, .. } = *bounds;
    let binding = AnalyzeStoredBinding { pc, end };
    let stored_binding = binding.analyze((self, body));
    let assigned_call = self.assigned_call_result_before_store(pc, store);
    let ordered_operand = AnalyzeStoredValueOrder {
      start,
      store_pc: pc,
      value_start,
    }
    .analyze((self, store, body));
    let retain_key = (AnalyzeStoredFieldKey { pc, end }).analyze((self, body, store));
    let statement = match store {
      Store::UpvalueField { index, key, value } => {
        let key = match key {
          Operand::Register(r)
            if stored_binding == Some(r) || ordered_operand == Some(r) || retain_key =>
          {
            Expr::RetainedLocal(r)
          }
          _ => super::rk(key.encoded()),
        };
        let value = match value {
          Operand::Register(r)
            if stored_binding == Some(r)
              || assigned_call == Some(r)
              || ordered_operand == Some(r) =>
          {
            Expr::RetainedLocal(r)
          }
          _ => super::rk(value.encoded()),
        };
        Stmt::assign(vec![field(Expr::TableUpvalue(index), key)], vec![value])
      }
      Store::Global {
        name: bx,
        source: a,
      } => {
        let value =
          if stored_binding == Some(a) || assigned_call == Some(a) || ordered_operand == Some(a) {
            Expr::RetainedLocal(a)
          } else {
            Reg(a)
          };
        Stmt::assign(vec![Expr::Global(bx)], vec![value])
      }
      Store::Upvalue {
        index: b,
        source: a,
      } => {
        let value =
          if stored_binding == Some(a) || assigned_call == Some(a) || ordered_operand == Some(a) {
            Expr::RetainedLocal(a)
          } else {
            Reg(a)
          };
        Stmt::assign(vec![Expr::Up(b)], vec![value])
      }
      Store::Field {
        table: a,
        key,
        value,
      } => {
        let (b, c) = (key.encoded(), value.encoded());
        let before_method = self.optimization == OptimizationLevel::Roundtrip
          && pc
            .checked_sub(1)
            .and_then(|prev| self.ins(prev))
            .is_some_and(|(op, dest, _, _, _)| op == Op::GetTable && dest == a)
          && matches!(self.ins(pc + 1), Some((Op::Method, base, receiver, _, _)) if base == a + 1 && receiver < a);
        // The guard's branch still allocates above the field receiver.
        let before_guard = self.optimization == OptimizationLevel::Roundtrip
          && b >= 256
          && c == a + 1
          && pc >= 3
          && matches!(self.ins(pc - 3), Some((Op::Call, base, _, 2, _)) if base == a)
          && matches!(self.ins(pc - 2), Some((Op::GetUpval | Op::GetGlobal, base, ..)) if base == c)
          && matches!(self.ins(pc - 1), Some((Op::Call, base, 1, 2, _)) if base == c)
          && self.ins(pc + 1).is_some_and(|(op, ..)| op.is_plain_test())
          && matches!(self.ins(pc + 2), Some((Op::Jmp, ..)))
          && self.branch_value_base(pc + 1) == Some(a + 1);
        let receiver = if before_method
          || before_guard
          || stored_binding == Some(a)
          || assigned_call == Some(a)
          || self.retains_assigned_field_receiver(pc, a, c)
          || self.retains_constructor_receiver(body, a, pc, end)
          || binding.retains_receiver(self, body, a)
        {
          Expr::RetainedLocal(a)
        } else {
          Reg(a)
        };
        // A pair of calls can update the key and value in parallel.
        // Both copies finish before SETTABLE reads the two locals.
        let copied_pair = self.optimization == OptimizationLevel::Roundtrip
          && c == b + 1
          && c < 256
          && pc >= start + 3
          && matches!(self.ins(pc - 1), Some((Op::Move, key, from, ..)) if key == b && from == b + 2)
          && matches!(self.ins(pc - 2), Some((Op::Move, value, from, ..)) if value == c && from == c + 2)
          && matches!(self.ins(pc - 3), Some((Op::Call, base, _, 2, _)) if base == c + 2);
        let key = if retain_key {
          Expr::RetainedLocal(b)
        } else if b + 1 == a
          && pc >= start + 2
          && self.f.compiler.computed_upvalue_keys
          && !(self.live_at(pc + 1) | self.captured_at(pc)).contains(b)
          // delayed_table_read marks an upvalue receiver only after
          // following the RHS to its store. The RHS can still have
          // instructions of its own between that load and this write.
          && body.iter().rev().take(STORE_WINDOW).find(|stmt| stmt.free_registers().contains(a))
            .is_some_and(|stmt| matches!(stmt, Stmt::Set(targets, values)
              if matches!((targets.as_slice(), values.as_slice()),
                ([Reg(table)], [Expr::TableUpvalue(_)]) if *table == a)))
        {
          Reg(b)
        } else if copied_pair
          || stored_binding == Some(b)
          || assigned_call == Some(b)
          || self.retains_key_before_next_store(pc, a, b, c)
        {
          Expr::RetainedLocal(b)
        } else {
          retain_local_operand(b, a)
        };
        // The first declaration after a close can reuse that slot. Keep
        // the declaration if the following guard still allocates above it.
        let table_after_close = self.optimization == OptimizationLevel::Roundtrip
          && a < c
          && c < 256
          && b >= 256
          && pc >= 2
          && matches!(self.ins(pc - 2), Some((Op::Close, closed, ..)) if closed == c)
          && matches!(self.ins(pc - 1), Some((Op::NewTable, dst, 0, 0, _)) if dst == c)
          && self.ins(pc + 1).is_some_and(|(op, ..)| op.is_plain_test())
          && matches!(self.ins(pc + 2), Some((Op::Jmp, ..)))
          && self.branch_value_base(pc + 1) == Some(c + 1);
        // A constructor can move into a local before the field store.
        // The store can finish the arm or leave the next expression
        // allocating above that binding.
        let assigned_record = self.optimization == OptimizationLevel::Roundtrip
          && a < c
          && matches!(pc.checked_sub(1).and_then(|at| self.ins(at)),
            Some((Op::Move, into, from, ..)) if into == c && from == c + 1)
          && body.split_last().is_some_and(|(_, prefix)| {
            super::constructors::remaining_record_fields(prefix, c + 1).is_some()
          })
          && (pc + 1 == end || self.prepared_value_base(pc + 1, end) == Some(c + 1));
        // TESTSET copies a successful operand down into an existing
        // binding. The field store reads that local at the join.
        let stored_choice = self.optimization == OptimizationLevel::Roundtrip
          && value_start.is_some_and(|test| {
            self
              .test_set_for_lift(test)
              .is_some_and(|test| test.copy.destination == c && test.copy.source > c)
              && self.plain_jump_target(test + 1) == Some(pc)
          });
        // The implicit return describes the outermost lexical frame.
        // An earlier return in a branch may use these slots as temporaries.
        let final_local = self.optimization == OptimizationLevel::Roundtrip
          && pc + 3 >= self.f.code.len()
          && self.f.final_local_count().is_some_and(|first| c < first)
          && matches!(self.ins(pc + 1), Some((Op::Return, ..)));
        let value = if copied_pair
          || final_local
          || stored_choice
          || table_after_close
          || assigned_record
          || self.optimization == OptimizationLevel::Roundtrip
            && pc >= start + 2
            && self.local_arithmetic_reassignment(pc - 1) == Some(c)
          || stored_binding == Some(c)
          || assigned_call == Some(c)
          || ordered_operand == Some(c)
          || self.retain_field_read_before_next_store(pc, a, c)
          || pc.checked_sub(1).is_some_and(|arithmetic| {
            matches!(
              self.field_arithmetic(arithmetic, start, end),
              Some(FieldArithmetic::ResultLocal)
            )
          }) {
          Expr::RetainedLocal(c)
        } else {
          retain_local_operand(c, a)
        };
        Stmt::assign(vec![field(receiver, key)], vec![value])
      }
    };
    self.track_write(pc, statement)
  }

  pub(super) fn fold_store_before_reuse(
    &self,
    pc: usize,
    next: usize,
    body: &mut Vec<Stmt>,
    statement: &mut Stmt,
  ) -> Option<()> {
    if self.optimization != OptimizationLevel::Roundtrip {
      return None;
    }
    if self
      .fold_global_store(pc, next, body, statement)
      .or_else(|| self.fold_closure_field(pc, next, body, statement))
      .or_else(|| self.fold_negated_field_update(pc, next, body, statement))
      .is_some()
    {
      return Some(());
    }
    let (Op::SetTable, table, key, value, _) = self.ins(pc)? else {
      return None;
    };
    let start = pc.checked_sub(3)?;
    if value != table + 1
      || key < 256
      || !matches!(self.ins(start), Some((Op::GetUpval, into, ..)) if into == table)
      || !matches!(self.ins(start + 1), Some((Op::GetGlobal, into, ..)) if into == value)
      || !matches!(self.ins(start + 2), Some((Op::GetTable, into, receiver, key, _))
        if into == value && receiver == value && key >= 256)
      || !matches!(self.ins(next), Some((Op::GetUpval | Op::GetGlobal, into, ..)) if into == table)
      || !matches!(self.ins(next + 1), Some((Op::Call, callee, 1, 1, _)) if callee == table)
      || (self.live_at(next) | self.captured_at(start)) & range(table, value + 1)
        != Registers::EMPTY
      || self.has_external_entry(start, next)
    {
      return None;
    }
    let before = body.len().checked_sub(3)?;
    let [Stmt::Set(up, upvalue), Stmt::Set(global, global_value), Stmt::Set(out, field_value)] =
      &body[before..]
    else {
      return None;
    };
    let ([Reg(table_slot)], [upvalue @ Expr::Up(_)]) = (up.as_slice(), upvalue.as_slice()) else {
      return None;
    };
    let ([Reg(global_slot)], [global_value @ Expr::Global(_)]) =
      (global.as_slice(), global_value.as_slice())
    else {
      return None;
    };
    let ([Reg(field_slot)], [Expr::Field(receiver, member)]) =
      (out.as_slice(), field_value.as_slice())
    else {
      return None;
    };
    if *table_slot != table
      || *global_slot != value
      || *field_slot != value
      || !matches!(receiver.as_ref(), Reg(slot) if *slot == value)
    {
      return None;
    }
    let target = field(upvalue.clone(), K(key - 256));
    let operand = field(global_value.clone(), member.as_ref().clone());
    let references = self.first_constant_references();
    if !crate::simplify::assignment_constants_in_order(
      &body[..before],
      std::slice::from_ref(&target),
      std::slice::from_ref(&operand),
      self.f.constant_pool(),
      |index| references.get(index).is_some_and(|&pc| pc < start),
    ) {
      return None;
    }
    body.truncate(before);
    *statement = Stmt::assign(vec![target], vec![operand]);
    Some(())
  }

  // Global and upvalue stores consume the temporary above the active
  // locals. A load into that slot on the continuing path can start a
  // separate binding, even when a direct test precedes the load.
  fn fold_global_store(
    &self,
    pc: usize,
    next: usize,
    body: &mut Vec<Stmt>,
    statement: &mut Stmt,
  ) -> Option<()> {
    let (prior @ Stmt::Set(to, from), Stmt::Set(dst, rhs)) = (body.last()?, &mut *statement) else {
      return None;
    };
    let ([Reg(slot)], [value], [Expr::Global(_) | Expr::Up(_)], [Reg(src)]) = (
      to.as_slice(),
      from.as_slice(),
      dst.as_slice(),
      rhs.as_slice(),
    ) else {
      return None;
    };
    let reused = self.graph.value_destination(next) == Some(*slot)
      || matches!(self.ins(next), Some((op, ..)) if op.is_plain_test())
        && self.graph.value_destination(next + 2) == Some(*slot);
    if slot != src
      || !reused
      || !(matches!(value, Expr::Closure {base, ..} if slot == base)
        || matches!(value, Expr::Global(_) | Expr::Up(_)))
      || (self.live_at(next) | self.captured_at(pc)).contains(*slot)
      || self.has_external_entry(to.range()?.start, next)
    {
      return None;
    }
    rhs[0] = value.clone();
    statement.absorb_write(prior);
    body.pop();
    Some(())
  }

  // A closure assignment may itself open a capture scope. Collapse
  // its receiver and value before a later declaration of either slot
  // can make them look like locals belonging to that scope.
  fn fold_closure_field(
    &self,
    pc: usize,
    next: usize,
    body: &mut Vec<Stmt>,
    statement: &mut Stmt,
  ) -> Option<()> {
    let (Op::SetTable, table, key, value, _) = self.ins(pc)? else {
      return None;
    };
    if value != table + 1 || key < 256 {
      return None;
    }
    let frame = range(table, value + 1);
    if self.all_captures & frame == Registers::EMPTY
      || (self.live_at(next) | self.captured_at(pc)) & frame != Registers::EMPTY
    {
      return None;
    }
    let before = body.len().checked_sub(2)?;
    let [Stmt::Set(receiver, source), Stmt::Set(out, values)] = &body[before..] else {
      return None;
    };
    let (
      [Reg(r)],
      [object @ (Expr::Up(_) | Expr::Global(_) | Expr::Field(..))],
      [Reg(s)],
      [closure @ Expr::Closure { base, .. }],
    ) = (
      receiver.as_slice(),
      source.as_slice(),
      out.as_slice(),
      values.as_slice(),
    )
    else {
      return None;
    };
    let origin = receiver.range()?;
    let made = out.range()?;
    if *r != table
      || *s != value
      || *base != value
      || origin.end != made.start
      || made.end != pc
      || self.has_external_entry(origin.start, next)
      || (object.reads() | closure.reads()) & frame != Registers::EMPTY
    {
      return None;
    }
    *statement = Stmt::assign(
      vec![field(object.clone(), K(key - 256))],
      vec![closure.clone()],
    )
    .at_operands(origin.start..next);
    body.truncate(before);
    Some(())
  }

  fn fold_negated_field_update(
    &self,
    pc: usize,
    next: usize,
    body: &mut Vec<Stmt>,
    statement: &mut Stmt,
  ) -> Option<()> {
    let (Op::SetTable, table, key, value, _) = self.ins(pc)? else {
      return None;
    };
    let start = pc.checked_sub(4)?;
    let (Op::GetGlobal, target, _, _, global) = self.ins(start)? else {
      return None;
    };
    if target != table
      || key < 256
      || value != table + 1
      || !matches!(self.ins(start+1),Some((Op::GetGlobal,dst,_,_,same)) if dst==value && same==global)
      || !matches!(self.ins(start+2),Some((Op::GetTable,dst,receiver,member,_)) if dst==value && receiver==value && member==key)
      || !matches!(self.ins(start+3),Some((Op::Not,dst,from,..)) if dst==value && from==value)
      || !matches!(self.ins(next),Some((Op::GetGlobal,dst,..)) if dst==table)
      || (self.live_at(next) | self.captured_at(start)) & range(table, value + 1)
        != Registers::EMPTY
      || self.has_external_entry(start, next)
    {
      return None;
    }
    let at = body.len().checked_sub(4)?;
    let [Stmt::Set(lhs, v1), Stmt::Set(rhs, v2), Stmt::Set(load, read), Stmt::Set(to, inverse)] =
      &body[at..]
    else {
      return None;
    };
    if lhs.as_slice() != [Reg(table)]
      || rhs.as_slice() != [Reg(value)]
      || load.as_slice() != [Reg(value)]
      || to.as_slice() != [Reg(value)]
      || v1.as_slice() != [Expr::Global(global)]
      || v2.as_slice() != [Expr::Global(global)]
      || read.as_slice() != [field(Reg(value), K(key - 256))]
      || !matches!(inverse.as_slice(),[Expr::Unary(UnaryOp::MaterializedNot,operand)] if operand.as_ref()==&Reg(value))
    {
      return None;
    }
    let member = field(Expr::Global(global), K(key - 256));
    *statement = Stmt::assign(
      vec![member.clone()],
      vec![Expr::Unary(UnaryOp::MaterializedNot, Box::new(member))],
    );
    body.truncate(at);
    Some(())
  }

  // With one register operand required, a literal load followed by a
  // self-read need not be a declaration. Lua leaves floating zero and
  // NaN results in the instruction stream to preserve their signs.
  fn keeps_constant_operation(&self, op: Arithmetic, left: usize, right: usize) -> bool {
    let (Some(l), Some(r)) = (self.f.constants.get(left), self.f.constants.get(right)) else {
      return false;
    };
    if matches!((l, r), (Constant::Integer(_), Constant::Integer(_)))
      && !matches!(op, Arithmetic::Power | Arithmetic::Divide)
    {
      return false;
    }
    let value = |c: &Constant| match c {
      Constant::Integer(n) => Some(*n as f64),
      Constant::Number(n) if self.f.number == 4 => Some(f32::from_bits(*n as u32) as f64),
      Constant::Number(n) => Some(f64::from_bits(*n)),
      _ => None,
    };
    let (Some(a), Some(b)) = (value(l), value(r)) else {
      return true;
    };
    let result = match op {
      Arithmetic::Add => a + b,
      Arithmetic::Subtract => a - b,
      Arithmetic::Multiply => a * b,
      Arithmetic::Power => a.powf(b),
      Arithmetic::Divide => a / b,
      Arithmetic::FloorDivide => (a / b).floor(),
      Arithmetic::Modulo => a % b,
      _ => return false,
    };
    result == 0.0 || result.is_nan() || self.f.number == 4 && (result as f32) == 0.0
  }

  fn arithmetic_operand(
    &self,
    pc: usize,
    bounds: &RegionBounds,
    a: usize,
    operator: Arithmetic,
    left: Operand,
    right: Operand,
  ) -> Expr {
    let RegionBounds { start, end, .. } = *bounds;
    let (b, c) = (left.encoded(), right.encoded());
    let layout = self.field_arithmetic(pc, start, end);
    // A numeric literal that fits in RK would be encoded directly as
    // an arithmetic operand. LOADK into the result slot followed by
    // a self-read preserves a separate initializer and assignment.
    // Lua also emits an explicit load for a constant expression it
    // cannot fold, such as 1 / 0. There is no intervening local there.
    let zero_divisor = matches!(
      operator,
      Arithmetic::Divide | Arithmetic::FloorDivide | Arithmetic::Modulo
    ) && matches!(
      right.constant().and_then(|i| self.f.constants.get(i)),
      Some(Constant::Integer(0) | Constant::Number(0))
    );
    let initializes_result = self.optimization == OptimizationLevel::Roundtrip
      && !zero_divisor
      && pc > start
      && ((b == a && c >= 256) || (c == a && b >= 256))
      && matches!(self.ins(pc - 1), Some((Op::LoadK, dst, _, _, constant))
        if dst == a && (constant < 256 || constant >= self.f.constant_pool().len())
          && self.f.constants.get(constant).is_some_and(Constant::is_number)
          && (self.f.compiler.dual_rk || !self.keeps_constant_operation(operator,
             left.constant().unwrap_or(constant), right.constant().unwrap_or(constant))))
      && !self.enters_span_after_start(pc - 1, pc);
    // A preceding arm writes this slot and joins another path at
    // the test. Preserve the update before the arithmetic reads it.
    let updated_choice = self.optimization == OptimizationLevel::Roundtrip
      && pc >= start + 4
      && (b == a && c < a || c == a && b < a)
      && self.reads_guard_result(pc, a)
      && self.graph.value_destination(pc - 4) == Some(a)
      && self.has_external_entry(pc - 4, pc - 2);
    let initialized_copy = self.optimization == OptimizationLevel::Roundtrip
      && pc > start
      && b == a
      // A lower local copied below the next allocation, or a higher
      // result copied down before the update, must keep its MOVE.
      && matches!(self.ins(pc - 1), Some((Op::Move, into, from, ..)) if into == a
        && (from < a && c < a && self.graph.value_destination(pc + 1) == Some(a + 1)
          || from > a && c >= 256))
      && !self.has_external_entry(pc - 1, pc + 1);
    let guard_result = a + 1;
    let initialized_before_guard = self.optimization == OptimizationLevel::Roundtrip
      && ((b == a && c == guard_result) || (c == a && b == guard_result))
      && matches!(pc.checked_sub(3).and_then(|at| self.ins(at)),
        Some((Op::Test, tested, _, 1, _)) if tested == guard_result)
      && (pc.saturating_sub(super::guards::MAX_GUARD_SETUP)..pc)
        .rev()
        .find(|&at| matches!(self.ins(at), Some((Op::LoadK, into, ..)) if into == a))
        .is_some_and(|at| self.guarded_arithmetic_reads_initializer(at, pc + 1, a));
    // The next literal is live and its guard allocates above it.
    // The preceding result therefore still occupies its own slot.
    let held_guard_result = initialized_before_guard
      && matches!(self.ins(pc + 1), Some((Op::LoadK, into, ..)) if into == guard_result + 1)
      && matches!(self.ins(pc + 2), Some((Op::GetUpval | Op::GetGlobal | Op::GetTable, into, ..)) if into == guard_result + 2)
      && self.live_at(pc + 2).contains(guard_result + 1)
      && !self.has_external_entry(pc, pc + 3);
    // A computation in a higher temporary can assign back to a local
    // before a second expression reads it into a lower destination.
    let reassigned = if self.optimization == OptimizationLevel::Roundtrip && pc >= start + 2 {
      self
        .local_arithmetic_reassignment(pc - 1)
        .filter(|&local| local > a)
    } else {
      None
    };
    let binding = AnalyzeArithmeticOperandBinding { start, pc, end };
    let key_input = a.checked_sub(1).filter(|&r| {
      pc > start
        && self.graph.value_destination(pc - 1) == Some(r)
        && matches!(self.ins(pc+1),Some((Op::GetUpval,table,..)) if r==table)
        && self.delayed_table_read(pc + 1, bounds.start, bounds.end, r)
    });
    let operand = |slot| {
      if key_input == Some(slot) {
        return Reg(slot);
      }
      if ((initializes_result
        || initialized_copy
        || updated_choice
        || initialized_before_guard
        || matches!(layout, Some(FieldArithmetic::ResultLocal)))
        && slot == a)
        || held_guard_result && slot == guard_result
        || reassigned == Some(slot)
        || binding.analyze((self, a, slot))
      {
        Expr::RetainedLocal(slot)
      } else {
        retain_local_operand(slot, a)
      }
    };
    // A copy into a lower destination followed by immediate reuse
    // or a jump needs a temporary that ends with this assignment.
    let copied = self.optimization == OptimizationLevel::Roundtrip
      && matches!(self.ins(pc + 1), Some((Op::Move, target, result, ..)) if result == a && target < a)
      && (self.graph.value_destination(pc + 2) == Some(a)
        || self.plain_jump_target(pc + 2).is_some())
      && !self.live_at(pc + 2).contains(a)
      && !self.has_external_entry(pc, pc + 2);
    Expr::Binary(
      operator.symbol(),
      Box::new(operand(b)),
      Box::new(operand(c)),
      (copied || matches!(layout, Some(FieldArithmetic::Temporaries))).then_some(a),
    )
  }

  fn field_arithmetic(&self, pc: usize, start: usize, end: usize) -> Option<FieldArithmetic> {
    let (base, left, right) = self.graph.arithmetic(pc)?;
    let setup = pc.checked_sub(3)?;
    if setup < start || pc + 1 >= end || left != base || right <= base || right >= 256 {
      return None;
    }
    let (Op::GetTable, loaded, receiver, key, _) = self.ins(setup)? else {
      return None;
    };
    if loaded != base
      || receiver >= base
      || key < 256
      || !matches!(self.ins(setup + 1), Some((Op::GetUpval | Op::GetGlobal, dst, ..)) if dst == right)
      || !matches!(self.ins(setup + 2), Some((Op::GetTable, dst, table, member, _))
        if dst == right && table == right && member >= 256)
      || !matches!(self.ins(pc + 1), Some((Op::SetTable, table, member, value, _))
        if table == receiver && member == key && value == base)
    {
      return None;
    }
    // Both arithmetic operands occupy the slots just used by the field
    // results. Otherwise a call may have reserved both as result locals.
    if right == base + 1 {
      return Some(FieldArithmetic::Temporaries);
    }
    let count = right - base;
    let call = setup.checked_sub(count + 1)?;
    (call >= start
      && matches!(self.ins(call), Some((Op::Call, result, _, results, _))
        if result == base && results == count + 1)
      && (call + 1..setup).rev().zip(base..right).all(|(pc, slot)| {
        matches!(self.ins(pc), Some((Op::SetTable, table, member, value, _))
          if table < base && member >= 256 && value == slot)
      }))
    .then_some(FieldArithmetic::ResultLocal)
  }
}
