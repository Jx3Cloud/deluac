//! Recover consecutive lexical bindings that use the same register frame.

use super::allocation::{
  branch_local_frame, first_test, guard_call_at, guard_call_base, guarded_return_base,
  loop_local_limit, operand_frame_base, uses_only_lower_registers,
};
use super::scopes::preserves_declaration_frame;
use super::{before, captures, live_in};
use crate::ir::{Expr, LocalScopeEnd, Stmt};
use crate::pass::{Analyze, Plan, Transform};
use crate::registers::{range, slot, Registers as Live};
use std::ops::Range;

pub(super) struct RecoverFrameScopes<'a> {
  pub changes: &'a [(usize, usize)],
  pub occupied: Live,
  pub roundtrip: bool,
  pub fresh_closures: bool,
}

pub(crate) struct RecoverCapturedFrameScopes {
  pub incoming: Live,
  pub captured: Live,
  pub fresh_closures: bool,
}

struct PlanFrameScopes<'a> {
  changes: &'a [(usize, usize)],
  occupied: Live,
  roundtrip: bool,
  fresh_closures: bool,
  captured_reuse: Option<&'a RecoverCapturedFrameScopes>,
}

#[derive(Clone, Copy)]
struct Declaration {
  at: usize,
  bindings: Live,
  occupied_before: Live,
}

struct FrameScopeExit {
  span: Range<usize>,
  bindings: Live,
  enclosing: Live,
  later_bindings: Vec<(usize, Live)>,
}

pub(crate) struct RecoverLiteralFrameScopes {
  pub incoming: Live,
}

struct AnalyzeLiteralFrameExits {
  incoming: Live,
}

impl Analyze<&[Stmt]> for AnalyzeLiteralFrameExits {
  type Facts = Vec<FrameScopeExit>;

  fn analyze(&self, body: &[Stmt]) -> Self::Facts {
    let live_at = initial_liveness(body);
    let mut first_uses = [None; 256];
    let mut exits: Vec<FrameScopeExit> = Vec::new();
    for (end, (statement, live)) in body.iter().zip(live_at.into_iter().rev()).enumerate() {
      if let Some(exit) = self.exit(body, &first_uses, end, live).filter(|exit| {
        exits
          .last()
          .is_none_or(|earlier| earlier.span.end <= exit.span.start)
      }) {
        for register in exit.bindings.iter() {
          first_uses[register] = None;
        }
        exits.push(exit);
      }
      for register in statement.free_registers().iter() {
        first_uses[register].get_or_insert(end);
      }
    }
    exits
  }
}

impl AnalyzeLiteralFrameExits {
  fn exit(
    &self,
    body: &[Stmt],
    first_uses: &[Option<usize>; 256],
    end: usize,
    live: Live,
  ) -> Option<FrameScopeExit> {
    let base = stored_closure_frame_base(&body[end])?;
    let top = operand_frame_base(body.get(end.checked_sub(1)?)?)?;
    if base >= top || top > first_uses.len() || live & !Live::below(base) != Live::EMPTY {
      return None;
    }
    let start = first_uses[base]?;
    let bindings = range(base, top);
    let (initializers, uses) = body.get(start..end)?.split_at_checked(top - base)?;
    if self.incoming & bindings != Live::EMPTY
      || uses.is_empty()
      || !initializers
        .iter()
        .zip(base..top)
        .enumerate()
        .all(|(offset, (stmt, slot))| {
          first_uses[slot] == Some(start + offset) && stmt.literal_initializer() == Some(slot)
        })
      || !uses
        .iter()
        .all(|stmt| preserves_declaration_frame(stmt, bindings, top, false, false))
      || captures(uses) & !Live::below(base) != Live::EMPTY
      || before(&body[start..end], Live::EMPTY, Live::ALL) & !Live::below(base) != Live::EMPTY
    {
      return None;
    }
    Some(FrameScopeExit {
      span: start..end,
      bindings,
      enclosing: Live::EMPTY,
      later_bindings: Vec::new(),
    })
  }
}

impl Transform<&mut Vec<Stmt>> for RecoverLiteralFrameScopes {
  type Output = ();

  fn apply(&self, body: &mut Vec<Stmt>) {
    let exits = AnalyzeLiteralFrameExits {
      incoming: self.incoming,
    }
    .analyze(body);
    apply_exits(body, exits, LocalScopeEnd::BeforeReuse);
  }
}

fn stored_closure_frame_base(statement: &Stmt) -> Option<usize> {
  let Stmt::Set(targets, values) = statement else {
    return None;
  };
  let ([target], [Expr::Closure { base, .. }]) = (targets.as_slice(), values.as_slice()) else {
    return None;
  };
  match target {
    Expr::Reg(dst) if dst == base => Some(*base),
    Expr::Global(_) | Expr::Up(_) => Some(*base),
    Expr::Field(receiver, key) if matches!(receiver.as_ref(), Expr::Global(_)) => {
      let Expr::K(index) = key.as_ref() else {
        return None;
      };
      // The receiver takes one slot before the closure. A key that
      // exceeds the RK range takes a second slot.
      base.checked_sub(1 + usize::from(*index >= 256))
    }
    _ => None,
  }
}

fn initial_liveness(body: &[Stmt]) -> Vec<Live> {
  body
    .iter()
    .rev()
    .scan(Live::EMPTY, |live, statement| {
      *live = live_in(statement, *live, Live::ALL);
      Some(*live)
    })
    .collect()
}

impl Plan<&[Stmt]> for PlanFrameScopes<'_> {
  type Output = Vec<FrameScopeExit>;

  fn plan(&self, body: &[Stmt]) -> Self::Output {
    let live_at = initial_liveness(body);
    let mut occupied = self.occupied;
    let mut declarations: [Option<Declaration>; 256] = [None; 256];
    let mut exits = Vec::new();
    let mut finished: Vec<Range<usize>> = Vec::new();
    for (index, (statement, live)) in body.iter().zip(live_at.into_iter().rev()).enumerate() {
      let reuse = operand_frame_base(statement)
        .or_else(|| {
          self
            .fresh_closures
            .then(|| statement.closure_initializer())
            .flatten()
        })
        .or_else(|| self.branch_base(statement))
        .or_else(|| {
          // A recovered capture scope can already own the table.
          // NEWTABLE still ends the previous binding in the same slot.
          let Stmt::Locals(bindings, inner, _) = statement else {
            return None;
          };
          let base = inner.first()?.table_destination()?;
          bindings.contains(base).then_some(base)
        })
        .or_else(|| {
          self
            .roundtrip
            .then(|| stored_closure_frame_base(statement))
            .flatten()
        })
        .or_else(|| {
          // Reusing a local in a loop can leave the previous occupant
          // alive during a callback in the body or the until condition.
          self
            .captured_reuse
            .is_none()
            .then(|| loop_local_limit(statement))
            .flatten()
        })
        .or_else(|| {
          if self.roundtrip && self.captured_reuse.is_none() {
            concat_frame(statement)
              .or_else(|| guarded_operand_frame(statement))
              .or_else(|| guarded_return_base(statement))
              .or_else(|| field_update_frame(statement))
              .or_else(|| {
                // A field load can open a new local in the first slot
                // of a group. The next allocation must reuse its second slot.
                let Stmt::Set(to, values) = statement else {
                  return None;
                };
                let ([Expr::Reg(base)], [Expr::Field(..)]) = (to.as_slice(), values.as_slice())
                else {
                  return None;
                };
                let previous = declarations.get(*base).copied().flatten()?;
                let next = body.get(index + 1)?;
                // A chained lookup needs a fresh receiver slot. The
                // adjacent local has ended when the result is tested
                // in the lower slot before any intervening statement.
                let nested = matches!(values.as_slice(), [Expr::Field(table, _)]
                  if matches!(table.as_ref(), Expr::Global(_) | Expr::Up(_) | Expr::Field(..)));
                let tested = match next {
                  Stmt::If(test, ..) => {
                    matches!(first_test(test), Expr::Reg(r) | Expr::RetainedLocal(r) if r==base)
                  }
                  Stmt::While(setup, test, ..) => setup.is_empty() && test.reads().contains(*base),
                  _ => false,
                };
                if nested
                  && index > previous.at + 1
                  && declarations.get(*base + 1).is_some_and(Option::is_some)
                  && tested
                {
                  return Some(*base);
                }
                (previous.bindings.count() > 1 && operand_frame_base(next) == Some(*base + 1))
                  .then_some(*base)
              })
          } else {
            None
          }
        });
      let shorter = shorter_group(&body[index..], &declarations);
      let named = named_change(statement, self.changes);
      if let Some(base) = reuse
        .or(shorter)
        .or(named)
        .filter(|&base| base < declarations.len())
      {
        if let Some(declaration) = declarations[base] {
          if let Some(exit) = self.exit(body, declaration, base, index, live, shorter == Some(base))
          {
            let after = finished.partition_point(|span| span.end <= exit.span.start);
            if finished
              .get(after)
              .is_none_or(|span| span.start >= exit.span.start)
            {
              finished.truncate(after);
              finished.push(exit.span.clone());
              // Earlier accesses in the recovered scope no longer keep
              // its registers occupied in the continuation.
              let below = Live::below(base);
              occupied =
                (occupied & below) | (declaration.occupied_before & !below) | exit.enclosing;
              declarations[base..].fill(None);
              exits.push(exit);
            }
          }
        }
      }
      // NEWTABLE reserves a fresh slot. Calls also start above all
      // active locals when their results stay in the callee's slots.
      // When separating captured frames, a CLOSURE that must open
      // a fresh slot also starts a new binding. Lua 5.1 can instead
      // write it directly to an existing local.
      let reserved = if self.roundtrip {
        statement
          .table_destination()
          .or_else(|| {
            self
              .captured_reuse
              .filter(|info| info.fresh_closures)
              .and_then(|_| statement.closure_initializer())
          })
          .map(slot)
          .or_else(|| statement.call_initializer())
          .map_or(occupied, |slots| occupied & !slots)
      } else {
        occupied
      };
      if let Some((base, bindings)) = declaration_slots(statement, reserved) {
        declarations[base] = Some(Declaration {
          at: index,
          bindings,
          occupied_before: occupied,
        });
      }
      occupied |= statement.free_registers();
    }
    exits
  }
}

// A CALL can reserve several locals even if none of its results is
// read. A shorter run of new initializers followed by an allocation
// inside that group establishes where the previous locals ended.
fn shorter_group(tail: &[Stmt], declarations: &[Option<Declaration>]) -> Option<usize> {
  // A direct guard need not allocate a slot of its own. The first
  // shorter group can start inside an arm. Check the liveness of
  // every path at the guard before ending the earlier scope.
  if let Stmt::If(test, yes, no) = tail.first()? {
    if !test.can_use_arm_frame() {
      return None;
    }
    return [yes, no]
      .into_iter()
      .filter_map(|arm| shorter_declaration(arm, declarations))
      .min();
  }
  shorter_declaration(tail, declarations)
}

fn shorter_declaration(mut tail: &[Stmt], declarations: &[Option<Declaration>]) -> Option<usize> {
  // A capture can already have put the new locals in their own scope.
  while let [Stmt::Locals(slots, body, _), ..] = tail {
    // A scoped declaration inside an arm has a distinct identity
    // even when its width matches that of the preceding group.
    if body.first().and_then(Stmt::local_initializer) == Some(*slots)
      && slots.count() > 1
      && captures(body) & *slots != Live::EMPTY
    {
      return slots.iter().next();
    }
    tail = body;
  }
  let Stmt::Set(targets, _) = tail.first()? else {
    return None;
  };
  let Expr::Reg(base) = targets.first()? else {
    return None;
  };
  let base = *base;
  let first = declarations.get(base)?.as_ref()?;
  let mut width = first.bindings.count();
  // Adjacent initializers can declare a group one slot at a time.
  // The exit check also verifies the allocation above these slots.
  if width == 1 {
    while declarations
      .get(base + width)
      .and_then(Option::as_ref)
      .is_some_and(|decl| decl.at == first.at + width && decl.bindings.count() == 1)
    {
      width += 1;
    }
  }
  if width < 2 {
    return None;
  }
  let mut top = base;
  for stmt in tail {
    // The closure itself may capture a member of the shorter group.
    // Its destination still identifies the first slot above those locals.
    if top > base && stmt.closure_initializer() == Some(top) {
      return Some(base);
    }
    if matches!(stmt, Stmt::Set(_, values)
        if values.iter().all(|value| value.reads() & !Live::below(top) == Live::EMPTY)
          && operand_frame_base(stmt).is_none_or(|frame| top==base && frame==base))
    {
      if let Some(slots) = stmt
        .local_initializer()
        .filter(|s| *s == range(top, top + s.count()))
      {
        top += slots.count();
        if top >= base + width {
          return None;
        }
        continue;
      }
    }
    if top == base {
      return None;
    }
    if matches!(stmt, Stmt::Return { site: Some(site), .. } if site.reserved == Live::below(top)) {
      return Some(base);
    }
    // A field store evaluates its receiver before the key and
    // then the value. A call in the key can start above an already
    // prepared receiver. Use the first temporary across all three.
    let address = match super::assignments::single_store(stmt) {
      Some((Expr::Field(table, key), _)) => [table.frame_base(), key.frame_base()],
      _ => [None, None],
    };
    let frame = operand_frame_base(stmt)
      .into_iter()
      .chain(address.into_iter().flatten())
      .min();
    if let Some(frame) = frame {
      return (frame == top).then_some(base);
    }
    // A branch or a loop can introduce locals in the old group's
    // upper slots. Only follow paths that take no input from them.
    // An allocation below the previous limit shows that the old
    // group no longer occupies all of its slots.
    if matches!(stmt, Stmt::If(..) | Stmt::Repeat(..))
      && live_in(stmt, Live::EMPTY, Live::EMPTY) & !Live::below(top) == Live::EMPTY
    {
      if let Some(frame) = super::allocation::local_limit(stmt) {
        if frame < base + width {
          return (frame >= top).then_some(base);
        }
      }
      continue;
    }
    let lower = |stmt: &Stmt| {
      uses_only_lower_registers(stmt, top, Live::EMPTY)
        || matches!(stmt, Stmt::Set(to, from) if matches!((to.as_slice(), from.as_slice()),
        ([Expr::Reg(r)], [value @ Expr::Binary("and" | "or", ..)]) if *r < top
          && value.reads() & !Live::below(top) == Live::EMPTY))
        || matches!(stmt, Stmt::Set(to, from) if matches!((to.as_slice(), from.as_slice()),
        ([Expr::RetainedLocal(r)], [Expr::K(_) | Expr::Bool(_) | Expr::Nil]) if *r < top))
    };
    if let Stmt::If(test, yes, no) = stmt {
      if matches!(first_test(test), Expr::Reg(r) | Expr::RetainedLocal(r) if *r < top)
        && yes.iter().chain(no).all(lower)
      {
        continue;
      }
    }
    if !lower(stmt) {
      return None;
    }
  }
  None
}

fn named_change(stmt: &Stmt, changes: &[(usize, usize)]) -> Option<usize> {
  if changes.is_empty() {
    return None;
  }
  let Stmt::Set(to, _) = stmt else {
    return None;
  };
  let Expr::Reg(base) = to.first()? else {
    return None;
  };
  let pc = to.range()?.start;
  changes.binary_search(&(pc, *base)).ok().map(|_| *base)
}

fn field_update_frame(statement: &Stmt) -> Option<usize> {
  match super::assignments::single_store(statement)? {
    (Expr::Field(..), Expr::Binary("or" | "and", left, _, Some(base)))
      if matches!(left.as_ref(), Expr::Field(..)) =>
    {
      Some(*base)
    }
    _ => None,
  }
}

// The compiler stages concatenation operands above all live locals.
// A guarded update can use the same slot as the preceding field test.
fn concat_frame(statement: &Stmt) -> Option<usize> {
  match statement {
    Stmt::Set(to, from) => match (to.as_slice(), from.as_slice()) {
      ([Expr::Reg(dst)], [Expr::Binary("..", _, _, Some(base))]) if dst < base => Some(*base),
      _ => None,
    },
    Stmt::If(test, yes, no) if no.is_empty() && matches!(test.expr, Expr::Field(..)) => {
      let base = concat_frame(yes.first()?)?;
      (test.reads() & !Live::below(base) == Live::EMPTY).then_some(base)
    }
    _ => None,
  }
}

fn guarded_operand_frame(statement: &Stmt) -> Option<usize> {
  let Stmt::If(test, yes, no) = statement else {
    return None;
  };
  if let Some(base) = guard_call_base(first_test(test))
    .filter(|&base| test.reads() & !Live::below(base) == Live::EMPTY)
    .or_else(|| branch_local_frame(test, yes, no))
  {
    return Some(base);
  }
  if !matches!(
    &test.expr,
    Expr::Reg(_) | Expr::RetainedLocal(_) | Expr::Binary("and" | "or", ..)
  ) {
    return None;
  }
  let [guarded] = yes.as_slice() else {
    return None;
  };
  let base = operand_frame_base(guarded)?;
  if !no.is_empty() && !matches!(no.as_slice(), [other] if operand_frame_base(other) == Some(base))
  {
    return None;
  }
  // Each nonempty arm must allocate at the same base, and the guard
  // can only read locals that remain in scope below it.
  (test.reads() & !Live::below(base) == Live::EMPTY).then_some(base)
}

impl PlanFrameScopes<'_> {
  fn branch_base(&self, statement: &Stmt) -> Option<usize> {
    if self.captured_reuse.is_some() {
      return None;
    }
    super::branch_frame(statement)
  }

  fn exit(
    &self,
    body: &[Stmt],
    declaration: Declaration,
    base: usize,
    end: usize,
    live: Live,
    shorter: bool,
  ) -> Option<FrameScopeExit> {
    let span = declaration.at..end;
    let reused = !Live::below(base);
    let enclosing = live & !declaration.occupied_before;
    // At entry, Lua can omit LOADNIL for every local below the first
    // allocation. The renderer declares these slots before the block.
    let entry_slots =
      span.start == 0 && declaration.occupied_before | enclosing == Live::below(base);
    if live & reused != Live::EMPTY || self.roundtrip && enclosing != Live::EMPTY && !entry_slots {
      return None;
    }
    let [Stmt::Set(_, values), uses @ ..] = &body[span.clone()] else {
      return None;
    };
    if let Some(info) = self.captured_reuse {
      // A freshly allocated closure or table can capture its own slot.
      // Release the previous frame before reserving that binding.
      let reused_frame = info.captured.contains(base)
        && (body[end].table_destination() == Some(base)
          || matches!(body[end], Stmt::Call { base: slot, .. } if slot == base)
          || body[end]
            .call_initializer()
            .is_some_and(|regs| regs.contains(base)));
      let stores_closure = stored_closure_frame_base(&body[end]) == Some(base);
      let closure_binding = body[end].closure_initializer() == Some(base);
      let table = matches!(values.as_slice(), [Expr::Table { .. }]);
      // A loaded receiver below the closure can reuse the slot of a
      // call whose result was last consumed by a preceding guard.
      let call = matches!(values.as_slice(), [Expr::Call(..) | Expr::Method(..)]);
      // An earlier allocation at this level already ended the call's
      // binding. Wrapping both scopes in a second local would move it.
      if call
        && reused_frame
        && uses
          .iter()
          .any(|stmt| operand_frame_base(stmt).is_some_and(|frame| frame <= base))
      {
        return None;
      }
      // The guard needs the table's slot for its first operand.
      // A capture beyond that reuse belongs to a later binding.
      let reuses_table = table && matches!(body[end], Stmt::While(..) | Stmt::If(..));
      if !(closure_binding
        || reuses_table
        || shorter && info.captured.contains(base)
        || (table || call) && (reused_frame || stores_closure))
      {
        return None;
      }
    }
    let top = base + declaration.bindings.count();
    let branch = self.roundtrip && self.branch_base(&body[end]) == Some(base);
    let owns_frame = match values.as_slice() {
      [Expr::Table {
        base: allocated, ..
      }] => *allocated == base,
      [Expr::Call(_, _, allocated) | Expr::Method(_, _, _, allocated)] => {
        let tested = self.roundtrip
          && matches!(uses,
          [Stmt::If(test, ..)] if matches!(&test.expr, Expr::Reg(r) | Expr::RetainedLocal(r) if *r == base));
        *allocated == base
          && (tested || shorter || branch || uses.iter().any(|stmt| uses_frame_boundary(stmt, top)))
      }
      [Expr::Nil | Expr::Bool(_) | Expr::K(_) | Expr::Unary(..) | Expr::Binary(..)] => {
        uses.iter().any(
          |stmt| matches!(stmt, Stmt::For(.., frame) | Stmt::Each(.., frame) if frame.base >= top),
        )
      }
      _ => false,
    };
    // A lookup or closure can put its result directly in a local. When
    // the next frame reuses the slot, limit its lifetime even in readable
    // source so weak references can clear at the original scope exit.
    let replaces_with_concat = matches!(&body[end], Stmt::Set(_, from)
      if matches!(from.as_slice(), [Expr::Binary("..", _, _, Some(slot))] if *slot == base));
    let computed_frame = !owns_frame
      && match values.as_slice() {
        [Expr::Field(..) | Expr::Closure { .. }] => true,
        [Expr::Reg(_) | Expr::RetainedLocal(_)] => {
          branch
            || shorter
            || replaces_with_concat
            || (operand_frame_base(&body[end]) == Some(base)
              && body[end].local_initializer() == Some(slot(base)))
        }
        [Expr::Nil
        | Expr::Bool(_)
        | Expr::K(_)
        | Expr::Unary(..)
        | Expr::Binary(..)
        | Expr::RetainedInitializer(..)] => {
          self.roundtrip
            || named_change(&body[end], self.changes) == Some(base)
            || replaces_with_concat
        }
        _ => false,
      };
    if (!owns_frame && !computed_frame)
      || captures(&body[span.clone()]) & reused != Live::EMPTY
      || before(&body[span.clone()], Live::EMPTY, Live::ALL) & reused != Live::EMPTY
    {
      return None;
    }
    // A table and an adjacent local can share the same inner scope.
    // Track both until the next allocation reuses the table's slot.
    let nested_declarations = matches!(values.as_slice(), [Expr::Table { .. }])
      && uses.first().and_then(Stmt::local_initializer) == Some(slot(top));
    // In readable source reserve all adjacent initializers supported by
    // the frame. Otherwise the renderer can hoist an uninitialized local
    // above the block and treat its first write as an assignment.
    let later_bindings = if !self.roundtrip
      || computed_frame
      || self.captured_reuse.is_some()
      || nested_declarations
      || enclosing != Live::EMPTY
    {
      let declarations = frame_declarations(declaration, top, uses)?;
      // A branch allocation confirms the end of the entire group.
      // Otherwise require a higher allocation to distinguish local
      // initializers from writes to temporary registers.
      let frame_top = top
        + declarations
          .iter()
          .map(|(_, slots)| slots.count())
          .sum::<usize>();
      // In simplified code an unused initializer may already be gone.
      // Only use the evidence from the arms when a prior operand frame
      // confirms the exact height above these locals.
      if !self.roundtrip
        && operand_frame_base(&body[end]).is_none()
        && self.branch_base(&body[end]) == Some(base)
        && !uses
          .iter()
          .any(|stmt| operand_frame_base(stmt) == Some(frame_top))
      {
        return None;
      }
      let reused_lookup = uses.is_empty()
        && matches!(values.as_slice(), [Expr::Field(..)])
        && (operand_frame_base(&body[end]) == Some(base)
          || self.fresh_closures && body[end].closure_initializer() == Some(base));
      if computed_frame
        && !reused_lookup
        && !branch
        && !uses.iter().any(|stmt| uses_frame_boundary(stmt, frame_top))
      {
        return None;
      }
      declarations
    } else {
      if !uses
        .iter()
        .all(|stmt| preserves_declaration_frame(stmt, declaration.bindings, top, false, false))
      {
        return None;
      }
      Vec::new()
    };
    Some(FrameScopeExit {
      span,
      bindings: declaration.bindings,
      enclosing: if self.roundtrip {
        Live::EMPTY
      } else {
        enclosing
      },
      later_bindings,
    })
  }
}

fn frame_declarations(
  first: Declaration,
  mut top: usize,
  uses: &[Stmt],
) -> Option<Vec<(usize, Live)>> {
  let mut locals = first.bindings;
  let mut used = first.occupied_before | locals;
  let mut declarations = Vec::new();
  for (offset, statement) in uses.iter().enumerate() {
    // An in-place assignment from operands already in the frame
    // keeps the same binding, even when two scopes would also fit.
    if !preserves_declaration_frame(statement, locals, top, false, false)
      && !uses_only_lower_registers(statement, top, Live::EMPTY)
    {
      return None;
    }
    // A first write to the next free slot can extend the frame. All
    // later allocations must still fit above that declaration.
    if let Some((_, bindings)) = declaration_slots(statement, used).filter(|(base, _)| *base == top)
    {
      top += bindings.count();
      locals |= bindings;
      declarations.push((first.at + 1 + offset, bindings));
    }
    used |= statement.free_registers();
  }
  Some(declarations)
}

fn uses_frame_boundary(statement: &Stmt, top: usize) -> bool {
  let uses = |body: &[Stmt]| body.iter().any(|stmt| uses_frame_boundary(stmt, top));
  operand_frame_base(statement)
    .or_else(|| concat_frame(statement))
    .is_some_and(|frame| frame >= top)
    || matches!(statement, Stmt::Set(_, values) if matches!(values.as_slice(), [Expr::Closure { base, .. }] if *base >= top))
    || match statement {
      Stmt::While(setup, test, body, _) => guard_call_at(test, top) || uses(setup) || uses(body),
      Stmt::If(test, yes, no) => guard_call_at(test, top) || uses(yes) || uses(no),
      Stmt::ElseIf(arms, tail) => uses(tail) || arms.iter().any(|(_, arm)| uses(arm)),
      Stmt::Locals(_, body, _) | Stmt::Repeat(body, ..) => uses(body),
      // A field assignment can consume the last local without
      // allocating a separate operand slot.
      Stmt::Set(to, from) if matches!(to.as_slice(), [Expr::Field(..)]) => {
        matches!(from.as_slice(), [Expr::Reg(r) | Expr::RetainedLocal(r)] if *r + 1 == top)
      }
      // Lua stages the first result above both locals before storing
      // the second one directly, then writes the saved first result.
      Stmt::Set(to, from) => matches!((to.as_slice(), from.as_slice()),
        ([Expr::Field(..), Expr::Field(..)], [Expr::RetainedLocal(a), Expr::RetainedLocal(b)])
          if *b + 1 == top && *a + 1 == *b),
      _ => false,
    }
}

fn declaration_slots(statement: &Stmt, occupied: Live) -> Option<(usize, Live)> {
  let Stmt::Set(targets, _) = statement else {
    return None;
  };
  let [Expr::Reg(base), ..] = targets.as_slice() else {
    return None;
  };
  let bindings = statement.local_initializer()?;
  let end = base + targets.len();
  (end <= 256
    && bindings == range(*base, end)
    && bindings & occupied == Live::EMPTY
    && targets
      .iter()
      .zip(*base..end)
      .all(|(target, register)| matches!(target, Expr::Reg(slot) if *slot == register)))
  .then_some((*base, bindings))
}

impl Transform<&mut Vec<Stmt>> for RecoverFrameScopes<'_> {
  type Output = ();

  fn apply(&self, body: &mut Vec<Stmt>) {
    let exits = PlanFrameScopes {
      changes: self.changes,
      occupied: self.occupied,
      roundtrip: self.roundtrip,
      fresh_closures: self.fresh_closures,
      captured_reuse: None,
    }
    .plan(body.as_slice());
    apply_exits(body, exits, LocalScopeEnd::Inferred);
  }
}

impl Transform<&mut Vec<Stmt>> for RecoverCapturedFrameScopes {
  type Output = ();

  fn apply(&self, body: &mut Vec<Stmt>) {
    if self.captured == Live::EMPTY {
      return;
    }
    let exits = PlanFrameScopes {
      changes: &[],
      occupied: self.incoming,
      roundtrip: true,
      fresh_closures: self.fresh_closures,
      captured_reuse: Some(self),
    }
    .plan(body.as_slice());
    apply_exits(body, exits, LocalScopeEnd::BeforeReuse);
  }
}

fn apply_exits(body: &mut Vec<Stmt>, exits: Vec<FrameScopeExit>, end: LocalScopeEnd) {
  if exits.is_empty() {
    return;
  }
  let mut source = std::mem::take(body).into_iter().enumerate();
  let mut output: Vec<(usize, Stmt)> = Vec::new();
  let mut next = 0;
  for FrameScopeExit {
    span,
    bindings,
    enclosing,
    later_bindings,
  } in exits
  {
    output.extend(source.by_ref().take(span.end - next));
    next = span.end;
    let first = output.partition_point(|(index, _)| *index < span.start);
    for (at, slots) in later_bindings.into_iter().rev() {
      let start = output.partition_point(|(index, _)| *index < at);
      // Plans are computed on the same input and applied inside out.
      // A nested scope may already own this initializer. Only a write
      // still present at its original position can introduce a binding.
      if !output
        .get(start)
        .is_some_and(|(index, stmt)| *index == at && stmt.local_initializer() == Some(slots))
      {
        continue;
      }
      let body = output
        .drain(start..)
        .map(|(_, statement)| statement)
        .collect();
      output.push((at, Stmt::Locals(slots, body, LocalScopeEnd::Shared)));
    }
    let inner = output.drain(first..).map(|(_, stmt)| stmt).collect();
    if enclosing != Live::EMPTY {
      // Readable mode can discard a nil initializer for a lower slot.
      // Restore its declaration outside the scope that needs to end.
      let targets = (0..256)
        .filter(|&slot| enclosing.contains(slot))
        .map(Expr::Reg)
        .collect();
      output.push((span.start, Stmt::assign(targets, vec![Expr::Nil])));
    }
    output.push((span.start, Stmt::Locals(bindings, inner, end)));
  }
  output.extend(source);
  body.extend(output.into_iter().map(|(_, statement)| statement));
}
