//! Recover lexical declarations from first writes to private registers.

mod captures;

use super::allocation::{first_test, guard_call_base};
use super::frame_scopes::RecoverFrameScopes;
use super::liveness::{before, live_in, reads};
use super::scopes::{scope_before_slot_reuse, scope_reused_loop_slots};
use crate::ir::{negate, Condition, Expr, LocalScopeEnd, Stmt};
use crate::pass::{Plan, Transform};
use crate::registers::{slot, Registers as Live};
pub(crate) use captures::captures_reusing_branch_slots;
use captures::PlanDeferredCapture;
use Expr::*;

#[derive(Clone, Copy)]
pub(crate) struct ScopeReservations<'a> {
  pub changes: &'a [(usize, usize)],
  pub entry: Live,
  // The first pass delimits earlier groups before a mixed nil
  // initializer can be split between an update and new bindings.
  pub revisit: bool,
  pub nil: Live,
  pub copied_results: &'a [usize],
  pub captured: Live,
  pub keep_nil_declarations: bool,
  pub fresh_closures: bool,
  pub unread_nils: &'a [(usize, Live)],
}

impl ScopeReservations<'_> {
  fn unread_slots(&self, stmt: &Stmt, occupied: Live) -> Live {
    // Even a dead nil store can drop the last strong reference to a
    // value. Only discard a private binding's first, unobserved write.
    let Stmt::Set(targets, values) = stmt else {
      return Live::EMPTY;
    };
    if !matches!(values.as_slice(), [Nil])
      || !targets.attributes.is_empty()
      || targets.declares_globals
    {
      return Live::EMPTY;
    }
    let Some(span) = targets.range().filter(|span| span.len() == 1) else {
      return Live::EMPTY;
    };
    let Ok(index) = self
      .unread_nils
      .binary_search_by_key(&span.start, |&(pc, _)| pc)
    else {
      return Live::EMPTY;
    };
    self.unread_nils[index].1
      & stmt.local_initializer().unwrap_or_default()
      & !(occupied | self.entry)
  }

  // Only an independent write to the complete group can take over a
  // declaration. A callback in an initializer can observe the old nil.
  fn transfer_initializer(&self, prior: &Stmt, next: &mut Stmt, occupied: Live) -> bool {
    let fresh = self.unread_slots(prior, occupied);
    if fresh == Live::EMPTY {
      return false;
    }
    next.allow_parallel_initializer(fresh);
    if prior.local_initializer() != Some(fresh) || next.local_initializer() != Some(fresh) {
      return false;
    }
    let (Stmt::Set(declaration, _), Stmt::Set(targets, values)) = (prior, next) else {
      return false;
    };
    if reads(values) & fresh != Live::EMPTY
      || !targets.attributes.is_empty()
      || targets.declares_globals
    {
      return false;
    }
    targets.declaration = declaration.range().map(|range| range.end);
    true
  }

  fn prepare_initializers(&self, body: &mut [Stmt], mut occupied: Live) {
    let mut statements = body.iter_mut();
    let Some(mut prior) = statements.next() else {
      return;
    };
    for next in statements {
      self.transfer_initializer(prior, next, occupied);
      occupied |= prior.free_registers();
      prior = next;
    }
  }

  // Inspect only blocks with an explicit group. The suffix facts refer
  // to the original writes, including the slots we may leave unnamed.
  fn recover_padding(&self, mut rest: &mut [Stmt], suffix: &[SuffixFacts], mut active: Live) {
    if !rest.iter().any(|stmt| {
      matches!(stmt, Stmt::Set(to, from) if to.len() > 1 && matches!(from.as_slice(), [Nil]))
    }) {
      return;
    }
    for after in suffix.iter().rev() {
      let Some((prior, tail)) = rest.split_first_mut() else {
        break;
      };
      recover_nil_padding(prior, tail, active, after.live, self.fresh_closures);
      active |= prior.free_registers();
      rest = tail;
    }
  }

  fn trim_unread_nils(
    &self,
    stmt: &mut Stmt,
    bound: Live,
    after: SuffixFacts,
    at_root: bool,
  ) -> bool {
    let mut dead = self.unread_slots(stmt, bound | after.live);
    if dead == Live::EMPTY {
      return false;
    }
    let Stmt::Set(targets, _) = stmt else {
      return false;
    };
    // A write made only in a branch still needs an outer declaration.
    // Keep such names together with their live siblings. A captured
    // binding also needs a direct initializer before its first use.
    let group = reads(targets);
    if at_root && group & (bound | self.entry) == Live::EMPTY && group & after.live != Live::EMPTY {
      dead &= !after.surviving_values;
    } else {
      dead &= !(self.captured & after.surviving_values);
    }
    if dead == Live::EMPTY {
      return false;
    }
    let discard = |t: &Expr| matches!(t, Reg(r) if dead.contains(*r));
    targets.regroup().retain(|t| !discard(t));
    targets.is_empty()
  }
}

impl Stmt {
  // A parallel store normally needs its destinations to be declared first.
  // When it immediately overwrites fresh nils, it can declare the names
  // itself. Restore that choice before RetainedLocal contributes to liveness.
  pub(crate) fn allow_parallel_initializer(&mut self, fresh: Live) {
    let Stmt::Set(targets, values) = self else {
      return;
    };
    if !targets.attributes.is_empty()
      || targets.declares_globals
      || !targets
        .iter()
        .all(|t| matches!(t, RetainedLocal(r) if fresh.contains(*r)))
      || reads(targets).count() != targets.len()
      || reads(values) & fresh != Live::EMPTY
    {
      return;
    }
    for target in targets.as_mut_slice() {
      if let RetainedLocal(r) = target {
        *target = Reg(*r);
      }
    }
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScopeKind {
  Arm,
  Iterator,
  ConditionalLoop,
}

#[derive(Clone, Copy, Default)]
struct SuffixFacts {
  used: Live,
  surviving_values: Live,
  live: Live,
  next_nil_group: Live,
  later_nil: Live,
  later_nested_nil: Live,
}

impl SuffixFacts {
  fn analyze(body: &[Stmt], nested_nil_slots: Live) -> Vec<Self> {
    Self::with_live_out(body, nested_nil_slots, Live::EMPTY)
  }

  fn with_live_out(body: &[Stmt], nested_nil_slots: Live, live: Live) -> Vec<Self> {
    let mut facts = Self {
      used: live,
      surviving_values: live,
      live,
      ..Self::default()
    };
    body
      .iter()
      .rev()
      .map(|statement| {
        let after = facts;
        facts.include(statement, nested_nil_slots);
        after
      })
      .collect()
  }

  fn include(&mut self, statement: &Stmt, nested_nil_slots: Live) {
    let initializer = statement.local_initializer().unwrap_or(Live::EMPTY);
    let nil = match statement {
      Stmt::Set(_, values) if matches!(values.as_slice(), [Nil]) => initializer,
      _ => Live::EMPTY,
    };
    self.next_nil_group = if nil.count() > 1 { nil } else { Live::EMPTY };
    let used = statement.free_registers();
    self.used |= used;
    // A nested scope can reuse the slot before the later nil declaration
    // if it has no read of the incoming value.
    let incoming_reads = match statement {
      Stmt::If(..) | Stmt::ElseIf(..) | Stmt::For(..) | Stmt::Each(..) => {
        live_in(statement, Live::EMPTY, Live::EMPTY)
      }
      _ => used,
    };
    self.later_nil = (self.later_nil & !incoming_reads) | nil;
    self.later_nested_nil = (self.later_nested_nil & !incoming_reads)
      | nested_nil_declarations(statement, nested_nil_slots & !(incoming_reads | self.live));
    self.surviving_values = (self.surviving_values | used) & !initializer;
    self.live = live_in(statement, self.live, Live::EMPTY);
  }

  fn reusable_nils(self) -> Live {
    self.later_nil | self.later_nested_nil
  }
}

// A guard can temporarily occupy a slot that a branch then captures.
// Run before reserving captures from the entire function, while we can
// distinguish earlier bindings from the new one inside the branch.
pub(crate) struct ReleaseGuardTemporaries {
  pub occupied: Live,
  pub captured: Live,
}

impl ReleaseGuardTemporaries {
  fn fold(&self, prior: &Stmt, guard: &mut Stmt, earlier: Live, after: Live) -> bool {
    let (Stmt::Set(to, from), Stmt::If(test, yes, no)) = (prior, &*guard) else {
      return false;
    };
    let (
      [Reg(r)],
      [value @ (Call(..) | Method(..) | Field(..) | Global(_) | Up(_) | Unary(..) | Binary(..))],
    ) = (to.as_slice(), from.as_slice())
    else {
      return false;
    };
    // A previous use can belong to a scope that has already ended.
    // The test records which inputs were written in its own setup,
    // uncaptured at the test and dead on both outgoing edges.
    if self.occupied.contains(*r)
      || earlier.contains(*r) && !test.prepared_inputs().contains(*r)
      || super::through(guard, after, Live::ALL).contains(*r)
    {
      return false;
    }
    let reuses = [yes, no].into_iter().any(|arm| {
      let mut first = arm.first();
      while let Some(Stmt::Locals(slots, body, _)) = first {
        if slots.contains(*r) {
          return true;
        }
        first = body.first();
      }
      // A closure can be copied down to an existing binding. Its
      // allocation still identifies the first free slot in the arm.
      first.is_some_and(|stmt| {
        matches!(stmt, Stmt::Set(_, values) if matches!(values.as_slice(), [Closure { base, .. }] if base == r))
          || super::operand_frame_base(stmt) == Some(*r)
      })
    });
    if !reuses || !super::substitute(guard, *r, value, self.captured) {
      return false;
    }
    guard.absorb_write(prior);
    true
  }
}

impl Transform<&mut Vec<Stmt>> for ReleaseGuardTemporaries {
  type Output = ();
  fn apply(&self, body: &mut Vec<Stmt>) {
    if !body
      .windows(2)
      .any(|pair| matches!(pair, [Stmt::Set(..), Stmt::If(..)]))
    {
      return;
    }
    let mut earlier = self.occupied;
    let mut kept = Vec::with_capacity(body.len());
    let suffix = SuffixFacts::analyze(body, Live::EMPTY);
    for (mut stmt, after) in std::mem::take(body)
      .into_iter()
      .zip(suffix.into_iter().rev())
    {
      if let Some(prior) = kept.last() {
        if self.fold(prior, &mut stmt, earlier, after.live) {
          kept.pop();
        } else {
          earlier |= prior.free_registers();
        }
      }
      kept.push(stmt);
    }
    *body = kept;
  }
}

fn test_frame(statement: &Stmt) -> Option<usize> {
  let Stmt::If(test, yes, no) = statement else {
    return None;
  };
  test
    .temporary_base()
    .or_else(|| guard_call_base(first_test(test)))
    .or_else(|| super::allocation::branch_local_frame(test, yes, no))
    .or_else(|| super::allocation::direct_guard_frame(test, yes, no))
}

fn mark_recursive_local(statement: &mut Stmt, slot: usize) {
  if statement.closure_initializer() != Some(slot) {
    return;
  }
  if let Stmt::Set(_, values) = statement {
    if let Closure {
      captures,
      recursive_declaration,
      ..
    } = &mut values[0]
    {
      *recursive_declaration |= captures.contains(&crate::ir::Capture::Local(slot));
    }
  }
}

// A scalar update or a direct test can use just the existing
// registers. Look past them to the first allocation. A return
// after a call can also show where the argument locals expired.
fn nil_group_limit(mut rest: &[Stmt], fresh_closures: bool) -> Option<usize> {
  while let [stmt, tail @ ..] = rest {
    let base = super::operand_frame_base(stmt)
      .or_else(|| stmt.closure_initializer().filter(|_| fresh_closures));
    if let Some(base) = base {
      if let (Stmt::Call { .. }, [ret @ Stmt::Return { .. }, ..]) = (stmt, tail) {
        return Some(super::operand_frame_base(ret).unwrap_or(base).min(base));
      }
      return Some(base);
    }
    match stmt {
      Stmt::Set(dst, _) if matches!(dst.as_slice(), [Reg(_)]) => {}
      Stmt::If(test, ..) if test.can_use_arm_frame() => {}
      Stmt::While(setup, test, ..) if setup.is_empty() && test.can_use_arm_frame() => {}
      _ => return None,
    }
    rest = tail;
  }
  None
}

// A single LOADNIL can include discarded values beyond the last
// binding. Keep all its writes on the right of '=' without allocating
// extra locals in the following statement's temporary slots.
fn recover_nil_padding(
  prior: &mut Stmt,
  rest: &[Stmt],
  occupied: Live,
  live: Live,
  fresh_closures: bool,
) {
  let Stmt::Set(to, from) = prior else {
    return;
  };
  if to.len() < 2
    || !matches!(from.as_slice(), [Nil])
    || !to.attributes.is_empty()
    || to.declares_globals
    || to.declaration.is_some()
    || !to.range().is_some_and(|span| span.len() == 1)
  {
    return;
  }
  let Reg(first) = to[0] else { return };
  if occupied.contains(first) || to.iter().enumerate().any(|(i, t)| *t != Reg(first + i)) {
    return;
  }
  let Some(base) = nil_group_limit(rest, fresh_closures) else {
    return;
  };
  if base > first && base - first < to.len() && live & !Live::below(base) == Live::EMPTY {
    from.resize(to.len(), Nil);
    to.regroup().truncate(base - first);
  }
}

pub(crate) fn scope_initializers(
  body: &mut Vec<Stmt>,
  mut earlier: Live,
  incoming: Option<Live>,
  reservations: ScopeReservations<'_>,
) {
  let mut bound = incoming.unwrap_or(earlier | reservations.captured);
  // An explicit inner declaration hides any capture of its register
  // from earlier bindings at this level.
  let occupied = earlier | (reservations.captured & super::captures(body));
  if !reservations.unread_nils.is_empty() {
    // Earlier includes slots reserved for future captures. Only
    // declarations that already exist can observe the initial clear.
    reservations.prepare_initializers(body, bound);
  }
  let suffix = SuffixFacts::analyze(body, reservations.nil & !reservations.entry);
  if reservations.keep_nil_declarations {
    reservations.recover_padding(body, &suffix, bound);
  }
  // Track fresh initializers whose slots can be reused by a later
  // guard. An assignment to an existing local cannot start such a scope.
  let mut declared = Live::EMPTY;
  let mut next_free = None;
  let mut released = Live::EMPTY;
  let mut suffix = suffix.into_iter().rev();
  body.retain_mut(|statement| {
    let after = suffix.next().unwrap();
    if !reservations.unread_nils.is_empty()
      && reservations.trim_unread_nils(statement, bound, after, incoming.is_some())
    {
      return false;
    }
    if reservations.keep_nil_declarations {
      // A self-capture in the previous expression's scratch slot starts
      // a new binding, even when a branch used the same slot as a local.
      // A run of local functions can also advance the frame one at a time.
      if let Some(slot) = next_free {
        mark_recursive_local(statement, slot);
      }
      next_free = match statement {
        Stmt::If(test, ..) => guard_call_base(first_test(test)).or_else(|| test_frame(statement)),
        Stmt::While(_, _, body, _) => body.first().and_then(super::operand_frame_base),
        Stmt::Set(targets, ..) if matches!(targets.as_slice(), [Field(..)]) => {
          super::operand_frame_base(statement)
        }
        _ => statement
          .closure_initializer()
          .map(|slot| slot + 1)
          .filter(|&slot| !reservations.nil.contains(slot)),
      };
      if let Some(base) = test_frame(statement).filter(|&base| declared.contains(base)) {
        // Keep enclosing bindings and values live past the conditional.
        // The remaining slots can be declared again inside either arm.
        earlier &= Live::below(base) | occupied | after.live;
        declared &= Live::below(base);
      }
      if let Stmt::Set(_, from) = &*statement {
        if matches!(
          from.as_slice(),
          [Call(..) | Method(..) | Field(..) | Table { .. }]
        ) {
          if let Some(slots) = statement
            .local_initializer()
            .filter(|&slots| slots & earlier == Live::EMPTY)
          {
            declared |= slots;
          }
        }
      }
    }
    // A capture in an arm after a finished scope cannot belong to
    // the earlier occupants of those slots. Let each arm declare its
    // own bindings, retaining test inputs and values live at the join.
    let available = if matches!(statement, Stmt::If(..)) {
      released
    } else {
      Live::EMPTY
    };
    scope_statement(
      statement,
      earlier & !available,
      after,
      ScopeReservations {
        nil: reservations.nil & !available,
        ..reservations
      },
    );
    released = match statement {
      Stmt::Locals(slots, _, LocalScopeEnd::BeforeReuse) => {
        *slots & reservations.captured & !reservations.entry
      }
      _ => Live::EMPTY,
    };
    if reservations.keep_nil_declarations {
      if let Some(plan) = (PlanDeferredCapture {
        captured: reservations.captured,
      })
      .plan(statement)
      {
        plan.apply(statement);
      }
      release_before_reloaded_arms(statement);
    }
    // A declaration inside a nested block releases its slot when it ends.
    let used = statement.free_registers();
    earlier |= used;
    bound |= used;
    true
  });
  RecoverFrameScopes {
    changes: reservations.changes,
    occupied,
    roundtrip: reservations.keep_nil_declarations,
    fresh_closures: reservations.fresh_closures,
  }
  .apply(body);
  if reservations.keep_nil_declarations {
    scope_before_slot_reuse(body, occupied);
  }
  scope_reused_loop_slots(body, occupied);
}

fn release_before_reloaded_arms(statement: &mut Stmt) {
  let Stmt::Locals(slots, body, end) = statement else {
    return;
  };
  if *end == LocalScopeEnd::BeforeReuse {
    return;
  }
  let [Stmt::Set(target, values), Stmt::If(test, yes, no)] = body.as_mut_slice() else {
    return;
  };
  let ([Reg(register)], [value @ Field(receiver, key)]) = (target.as_slice(), values.as_slice())
  else {
    return;
  };
  if *slots != slot(*register)
    || !matches!((receiver.as_ref(), key.as_ref()), (Global(_) | Up(_), K(_)))
  {
    return;
  }
  let matches_test = |test: &Expr| matches!(test, Reg(r) | RetainedLocal(r) if r==register);
  let predicate = if matches_test(test) {
    value.clone()
  } else if matches!(&test.expr,Unary(crate::ir::UnaryOp::Not | crate::ir::UnaryOp::MaterializedNot,inner) if matches_test(inner))
  {
    negate(value.clone())
  } else {
    return;
  };
  let reload = |arm: &[Stmt]| {
    let first = match arm {
      [Stmt::Locals(bound, inner, ..)] if bound.contains(*register) => inner.first(),
      _ => arm.first(),
    };
    match first {
      Some(Stmt::Set(to, from)) => match (to.as_slice(), from.as_slice()) {
        ([Reg(dst)], [Global(index)]) if dst == register => Some(*index),
        _ => None,
      },
      _ => None,
    }
  };
  let Some(reloads) = reload(yes) else {
    return;
  };
  if reload(no) != Some(reloads) {
    return;
  }
  let overwrite = |arm: &mut Vec<Stmt>| {
    let existing = matches!(arm.as_slice(), [Stmt::Locals(bound,..)] if bound.contains(*register));
    let mut arm = std::mem::take(arm);
    if !existing {
      arm = vec![Stmt::locals(*slots, arm)];
    }
    arm
  };
  test.expr = predicate;
  *yes = overwrite(yes);
  *no = overwrite(no);
  *statement = body.pop().unwrap();
}

fn scope_statement(
  statement: &mut Stmt,
  earlier: Live,
  after: SuffixFacts,
  reservations: ScopeReservations<'_>,
) {
  // A call producing several results at its callee slot creates fresh
  // bindings. An assignment into existing locals would copy down from
  // a higher frame. Later captures need not occupy this iteration's slots.
  let fresh = if reservations.keep_nil_declarations {
    let first = match &*statement {
      Stmt::While(setup, _, body, _) => setup.first().or_else(|| body.first()),
      Stmt::Repeat(body, ..) => body.first(),
      _ => None,
    };
    first
      .and_then(Stmt::call_initializer)
      .filter(|slots| {
        slots.count() > 1 && *slots & (reservations.entry | after.live) == Live::EMPTY
      })
      .unwrap_or_default()
  } else {
    Live::EMPTY
  };
  let earlier = earlier & !fresh;
  let reservations = ScopeReservations {
    captured: reservations.captured & !fresh,
    ..reservations
  };
  let live = earlier | after.live;
  match statement {
    Stmt::For(first, bounds, body, captures) => scope_iterator(
      body,
      live | reads(bounds) | Live::below(*first + 1),
      after.reusable_nils(),
      captures.reusable,
      reservations,
    ),
    Stmt::Each(first, count, iter, body, captures) => scope_iterator(
      body,
      live | reads(iter) | Live::below(*first + *count),
      after.reusable_nils(),
      captures.reusable,
      reservations,
    ),
    Stmt::Locals(slots, body, end) => {
      let later = if reservations.keep_nil_declarations {
        // Later scopes can reuse higher slots once this scope closes.
        // Writes to enclosing slots still belong to their outer bindings.
        let enclosing = slots.iter().next().map_or(Live::ALL, Live::below);
        after.live | (after.used & enclosing)
      } else {
        after.used
      };
      if *end == LocalScopeEnd::Inferred {
        // A previous pass can end a lower binding before this arm.
        // Keep every fresh slot of the same LOADNIL in one declaration
        // so that a new lower slot is not allocated after its siblings.
        if let Some(group) = body.first().and_then(nil_initializer) {
          if *slots & !group == Live::EMPTY && group & reservations.captured == Live::EMPTY {
            *slots |= group & !(earlier | later | reservations.entry);
          }
        }
        scope_capture_initializers(slots, body, earlier | later, reservations.captured);
      }
      // A closure declared at the start of this block reserves its
      // own register. Higher slots that appeared before the block may
      // now be declared inside it. Retain any live inputs.
      let earlier = if let Some(base) =
        body
          .first()
          .and_then(Stmt::closure_initializer)
          .filter(|&base| {
            reservations.keep_nil_declarations
              && *slots == slot(base)
              && matches!(end, LocalScopeEnd::Inferred | LocalScopeEnd::Shared)
          }) {
        earlier & (Live::below(base) | reservations.entry | before(body, Live::EMPTY, Live::ALL))
      } else {
        earlier
      };
      let outside = earlier | later | *slots;
      // NEWTABLE can start a fresh scope even when a later closure reuses
      // the slot. If this block already owns that allocation, process only
      // its suffix so that the same table is not declared a second time.
      if *end == LocalScopeEnd::BeforeReuse
        && body
          .first()
          .and_then(Stmt::table_destination)
          .is_some_and(|dst| *slots == slot(dst))
      {
        let mut suffix = body.split_off(1);
        scope_suffix(
          &mut suffix,
          outside | body[0].free_registers(),
          ScopeKind::Arm,
          reservations,
        );
        body.extend(suffix);
      } else {
        // A recovered scope owns the initial nil even when another
        // closure uses its slot elsewhere. Keep the declaration in
        // place when the next statement only writes on some paths.
        if !reservations.unread_nils.is_empty() {
          if let [first, second, ..] = body.as_mut_slice() {
            if reservations.transfer_initializer(first, second, !*slots) {
              body.remove(0);
            }
          }
        }
        scope_suffix(body, outside, ScopeKind::Arm, reservations);
      }
    }
    Stmt::If(test, yes, no) => scope_if_arms(yes, no, live | test.reads(), after, reservations),
    Stmt::ElseIf(arms, tail) => scope_ladder(arms, tail, live, reservations),
    Stmt::While(setup, test, body, ..) => {
      scope_while(setup, test, body, earlier, after, reservations)
    }
    Stmt::Repeat(body, test, _, base) => {
      // Unlike a while header, the until expression is evaluated in
      // the body's scope. Its first temporary bounds the live locals
      // even if the test reads only values from the enclosing block.
      if reservations.keep_nil_declarations && base.is_none() {
        *base = test.temporary_base();
      }
      // A later initializer can reuse the tested slot for a closure.
      // Its capture does not extend backwards across the repeat loop.
      let mut local = reservations;
      if reservations.keep_nil_declarations && reservations.captured != Live::EMPTY {
        if let Some(slots) = body.first().and_then(Stmt::local_initializer) {
          let occupied = live | reservations.entry | after.surviving_values | super::captures(body);
          local.captured &= !(slots & test.reads() & !occupied);
        }
      }
      scope_repeat(body, test, base, live, local)
    }
    _ => {}
  }
}

fn scope_capture_initializers(
  scope: &mut Live,
  body: &mut Vec<Stmt>,
  mut seen: Live,
  captured: Live,
) {
  let Some(first) = scope.iter().next() else {
    return;
  };
  if *scope & !captured != Live::EMPTY
    || body.first().and_then(Stmt::local_initializer) == Some(*scope)
  {
    return;
  }
  seen &= !*scope;
  let mut pending = *scope;
  let mut declarations = Vec::new();
  for (index, statement) in body.iter().enumerate() {
    if let Some(frame) = statement.local_initializer() {
      let start = frame.iter().next().unwrap();
      // The call can also introduce uncaptured locals immediately below
      // the first capture, either separately or in the same result list.
      let introduces_lower = start < first && statement.call_initializer().is_some();
      let lower = index == 0 && introduces_lower && frame == crate::registers::range(start, first);
      if (lower || frame & pending != Live::EMPTY && (start >= first || introduces_lower))
        && frame == crate::registers::range(start, start + frame.count())
        && frame & seen == Live::EMPTY
      {
        pending &= !frame;
        declarations.push((index, frame));
      }
    }
    if pending == Live::EMPTY {
      break;
    }
    // A loop can use a later capture slot as an iteration local. The
    // loop analysis already proved it dead on entry and exit and free
    // of captures in the body. The bounds still run in the outer scope.
    let used = match statement {
      Stmt::If(..) | Stmt::ElseIf(..) => {
        let fresh = body
          .get(index + 1)
          .and_then(Stmt::call_initializer)
          .unwrap_or_default();
        (statement.free_registers() & !fresh)
          | live_in(statement, Live::EMPTY, Live::EMPTY)
          | super::new_captures(statement)
      }
      Stmt::For(_, bounds, _, captures) | Stmt::Each(_, _, bounds, _, captures) => {
        statement.free_registers() & !captures.reusable | reads(bounds)
      }
      _ => statement.free_registers(),
    };
    if used & pending != Live::EMPTY {
      return;
    }
    seen |= match statement {
      Stmt::If(..) | Stmt::ElseIf(..) => live_in(statement, Live::EMPTY, Live::EMPTY),
      _ => used,
    };
  }
  if pending != Live::EMPTY {
    return;
  }
  // Bind each initializer at its original position. The nested
  // declarations stay in scope through the same closing boundary.
  *scope = Live::EMPTY;
  for (index, frame) in declarations.into_iter().rev() {
    if index == 0 {
      *scope = frame;
    } else {
      let suffix = body.split_off(index);
      body.push(Stmt::Locals(frame, suffix, LocalScopeEnd::Shared));
    }
  }
}

fn scope_iterator(
  body: &mut Vec<Stmt>,
  outside: Live,
  later_nil: Live,
  reusable_captures: Live,
  reservations: ScopeReservations<'_>,
) {
  let outside = outside & !reusable_captures;
  let reusable = later_nil & !(outside | reservations.entry | reservations.captured);
  let reservations = ScopeReservations {
    nil: reservations.nil & !reusable,
    captured: reservations.captured & !reusable_captures,
    ..reservations
  };
  scope_suffix(body, outside, ScopeKind::Iterator, reservations);
}

fn scope_suffix(
  body: &mut Vec<Stmt>,
  outside: Live,
  kind: ScopeKind,
  reservations: ScopeReservations<'_>,
) {
  scope_initializers(body, outside, None, reservations);
  apply_declarations(body, plan_declarations(body, outside, kind, reservations));
}

fn apply_declarations(body: &mut Vec<Stmt>, declarations: Vec<(usize, Live)>) {
  for (index, slots) in declarations.into_iter().rev() {
    let suffix = body.split_off(index);
    body.push(Stmt::locals(slots, suffix));
  }
}

fn plan_declarations(
  body: &[Stmt],
  outside: Live,
  kind: ScopeKind,
  reservations: ScopeReservations<'_>,
) -> Vec<(usize, Live)> {
  let reserved = match kind {
    ScopeKind::Iterator => Live::EMPTY,
    ScopeKind::Arm => {
      let private = reservations.nil & !(outside | reservations.entry | reservations.captured);
      reservations.nil & !iterator_nil_updates(body, private)
    }
    ScopeKind::ConditionalLoop => reservations.nil,
  };
  let mut seen = outside;
  body
    .iter()
    .enumerate()
    .filter_map(|(index, statement)| {
      let local = statement
        .local_initializer()
        .and_then(|slots| {
          // A single LOADNIL can update an earlier declaration and
          // introduce the rest of its slots inside this same block.
          // An arm that returns has no join. Elsewhere split a
          // mixed group only once earlier scopes are known.
          if matches!(statement, Stmt::Set(_, values) if matches!(values.as_slice(), [Nil]))
            && slots & reservations.captured == Live::EMPTY
            && (slots & outside == Live::EMPTY
              || kind == ScopeKind::Arm && matches!(body.last(), Some(Stmt::Return { .. }))
              || reservations.revisit && kind != ScopeKind::Iterator)
          {
            let fresh = slots & !seen;
            (fresh != Live::EMPTY).then_some(fresh)
          } else {
            Some(slots)
          }
        })
        .filter(|slots| {
          *slots & seen == Live::EMPTY
            && (*slots & reserved == Live::EMPTY
              || can_reuse_reserved_slots(statement, body.get(index + 1), kind, reservations))
            && (index == 0
              || slots.count() == 1
              || kind == ScopeKind::Arm
              || !matches!(statement, Stmt::Set(targets, _)
              if targets.range().is_some_and(|span|
                reservations.copied_results.binary_search(&span.end).is_ok())))
        });
      seen |= statement.free_registers();
      local.map(|slots| (index, slots))
    })
    .collect()
}

fn iterator_nil_updates(body: &[Stmt], mut candidates: Live) -> Live {
  let mut updates = Live::EMPTY;
  for (index, statement) in body.iter().enumerate() {
    if candidates == Live::EMPTY {
      break;
    }
    let first_value = match statement {
      Stmt::Set(to, from) => match (to.as_slice(), from.as_slice()) {
        ([Reg(register)], [K(_) | Bool(_)]) if candidates.contains(*register) => Some(*register),
        _ => None,
      },
      _ => None,
    };
    if let Some(register) = first_value {
      let reset = slot(register);
      if let [Stmt::For(_, _, iteration, frame) | Stmt::Each(_, _, _, iteration, frame), rest @ ..] =
        &body[index + 1..]
      {
        // These controls allocate above the initialized local. The nil
        // write updates that same binding if the suffix reads it after the loop.
        if frame.base == register + 1
          && before(rest, Live::EMPTY, Live::EMPTY).contains(register)
          && writes_nil(iteration, register)
        {
          updates |= reset;
        }
      }
    }
    candidates &= !statement.free_registers();
  }
  updates
}

fn writes_nil(body: &[Stmt], register: usize) -> bool {
  body.iter().any(|statement| match statement {
    Stmt::Set(to, from) => matches!((to.as_slice(), from.as_slice()),
      ([Reg(dst) | RetainedLocal(dst)], [Nil]) if *dst == register),
    Stmt::If(_, yes, no) => writes_nil(yes, register) || writes_nil(no, register),
    Stmt::ElseIf(arms, tail) => {
      writes_nil(tail, register) || arms.iter().any(|(_, arm)| writes_nil(arm, register))
    }
    Stmt::Locals(slots, body, _) if !slots.contains(register) => writes_nil(body, register),
    _ => false,
  })
}

fn can_reuse_reserved_slots(
  statement: &Stmt,
  following: Option<&Stmt>,
  kind: ScopeKind,
  reservations: ScopeReservations<'_>,
) -> bool {
  let Stmt::Set(targets, values) = statement else {
    return false;
  };
  if targets.declaration.is_some() {
    return true;
  }
  match values.as_slice() {
    [Nil] => {
      // A private clear inside one arm need not reserve a slot
      // before the condition or shadow a sibling's first write.
      let private = statement.local_initializer().is_some_and(|slots| {
        slots & reservations.entry == Live::EMPTY
          && (reservations.keep_nil_declarations || slots & reservations.captured == Live::EMPTY)
      });
      match kind {
        ScopeKind::Arm => private || targets.len() > 1,
        ScopeKind::ConditionalLoop => reservations.keep_nil_declarations,
        ScopeKind::Iterator => false,
      }
    }
    // A private lookup can occupy the slot that an adjacent nil
    // clears. Declaring it outside the arm would shift earlier calls.
    [Field(..) | Global(_)] if kind == ScopeKind::Arm && !reservations.keep_nil_declarations => {
      let ([Reg(r)], Some(Stmt::Set(next, values))) = (targets.as_slice(), following) else {
        return false;
      };
      !(reservations.entry | reservations.captured).contains(*r)
        && matches!(values.as_slice(), [Nil])
        && next.contains(&Reg(*r))
    }
    // Direct results can declare locals at the call's temporary slots.
    [Call(_, _, base) | Method(_, _, _, base)] => targets
      .iter()
      .enumerate()
      .all(|(i, to)| matches!(to, Reg(r) if *r == *base + i)),
    [Binary("..", first, ..)] if kind == ScopeKind::Arm && reservations.keep_nil_declarations => {
      let ([Reg(register)], Some(Stmt::Set(next, values))) = (targets.as_slice(), following) else {
        return false;
      };
      // The first concatenation consumes the call's frame. Its result
      // stays local to this arm for the following update to a lower slot.
      matches!(first.as_ref(), Call(_, _, base) | Method(_, _, _, base) if base == register)
        && matches!((next.as_slice(), values.as_slice()), ([Reg(target)], [Binary("..", left, ..)])
          if target < register && matches!(left.as_ref(), Reg(slot) | RetainedLocal(slot) if slot == register))
    }
    _ => false,
  }
}

fn nil_initializer(statement: &Stmt) -> Option<Live> {
  match statement {
    Stmt::Set(_, values) if matches!(values.as_slice(), [Nil]) => statement.local_initializer(),
    _ => None,
  }
}

fn nil_initializers(body: &[Stmt]) -> Live {
  if let [Stmt::If(_, yes, no)] = body {
    return nil_initializers(yes) | nil_initializers(no);
  }
  body
    .iter()
    .filter_map(nil_initializer)
    .fold(Live::EMPTY, |slots, initialized| slots | initialized)
}

fn nested_nil_declarations(statement: &Stmt, slots: Live) -> Live {
  if slots == Live::EMPTY {
    return Live::EMPTY;
  }
  match statement {
    Stmt::If(_, yes, no) => first_nested_nils(yes, slots) | first_nested_nils(no, slots),
    Stmt::ElseIf(arms, tail) => arms
      .iter()
      .fold(first_nested_nils(tail, slots), |found, (_, arm)| {
        found | first_nested_nils(arm, slots)
      }),
    Stmt::For(first, _, body, _) => first_nested_nils(body, slots & !Live::below(*first + 1)),
    Stmt::Each(first, count, _, body, _) => {
      first_nested_nils(body, slots & !Live::below(*first + *count))
    }
    _ => Live::EMPTY,
  }
}

fn first_nested_nils(body: &[Stmt], slots: Live) -> Live {
  let mut live = Live::EMPTY;
  let mut declarations = Live::EMPTY;
  for statement in body.iter().rev() {
    let introduced = match statement {
      Stmt::Set(_, values) if matches!(values.as_slice(), [Nil]) => {
        statement.local_initializer().unwrap_or(Live::EMPTY)
      }
      Stmt::Locals(locals, body, _) => first_nested_nils(body, slots & !(*locals | live)),
      _ => nested_nil_declarations(statement, slots & !live),
    };
    declarations = (declarations & !statement.free_registers()) | (introduced & slots);
    live = live_in(statement, live, Live::EMPTY);
  }
  declarations
}

fn scope_if_arms(
  yes: &mut Vec<Stmt>,
  no: &mut Vec<Stmt>,
  outside: Live,
  after: SuffixFacts,
  reservations: ScopeReservations<'_>,
) {
  let yes_inputs = before(yes, Live::EMPTY, Live::EMPTY);
  let no_inputs = before(no, Live::EMPTY, Live::EMPTY);
  let independent = !(after.live | yes_inputs | no_inputs);
  // A following nil declaration can reuse the locals in either
  // arm, including slots that are captured only after the join.
  let yes_captured_calls =
    private_call_bindings(yes, independent, after.next_nil_group, reservations);
  let no_captured_calls =
    private_call_bindings(no, independent, after.next_nil_group, reservations);
  let yes_nil = nil_initializers(yes);
  let no_nil = nil_initializers(no);
  // The following nil declaration can reuse a temporary for an unused read.
  let field_read_slots = |arm: &[Stmt], sibling: &[Stmt]| match arm {
    [statement @ Stmt::Set(_, values)]
      if sibling.is_empty() && matches!(values.as_slice(), [Field(..)]) =>
    {
      statement.local_initializer().unwrap_or(Live::EMPTY) & after.next_nil_group
    }
    _ => Live::EMPTY,
  };
  // A later declaration can reuse a slot that is private to this arm.
  let reusable = after.reusable_nils();
  let yes_reuse = field_read_slots(yes, no) | reusable;
  let no_reuse = field_read_slots(no, yes) | reusable;
  scope_arm(
    yes,
    (outside | no_inputs) & !yes_captured_calls,
    no_nil,
    yes_reuse,
    reservations,
  );
  scope_arm(
    no,
    (outside | yes_inputs) & !no_captured_calls,
    yes_nil,
    no_reuse,
    reservations,
  );
}

fn private_call_bindings(
  body: &[Stmt],
  independent: Live,
  cleared: Live,
  reservations: ScopeReservations<'_>,
) -> Live {
  // A call or a table must allocate above the active locals. A
  // returning arm can reuse those slots before a closure captures
  // them on the continuing path, even without an explicit clear.
  if !reservations.keep_nil_declarations {
    return body
      .first()
      .and_then(|first| {
        first.call_initializer().or_else(|| {
          let dst = first.table_destination()?;
          (super::operand_frame_base(first) == Some(dst)).then(|| slot(dst))
        })
      })
      .filter(|&slots| slots & independent == slots && slots & reservations.captured != Live::EMPTY)
      .unwrap_or_default();
  }
  if independent & (reservations.captured | cleared) == Live::EMPTY {
    return Live::EMPTY;
  }
  let mut unused = independent;
  let captured = super::captures(body) & reservations.captured;
  let private = |stmt: &Stmt, available: Live| {
    stmt
      .call_initializer()
      .or_else(|| {
        let Stmt::Set(to, from) = stmt else {
          return None;
        };
        let ([Reg(dst)], [choice @ Binary("and" | "or", ..)]) = (to.as_slice(), from.as_slice())
        else {
          return None;
        };
        (guard_call_base(first_test(choice)) == Some(*dst))
          .then(|| stmt.local_initializer())
          .flatten()
      })
      .filter(|&frame| frame & available == frame && frame & (captured | cleared) != Live::EMPTY)
      .unwrap_or_default()
  };
  let mut released = Live::EMPTY;
  for statement in body {
    if let Stmt::If(test, yes, no) = statement {
      // An early return can stage its call results in the same slots
      // that a later closure captures on the continuing path.
      for arm in [yes, no] {
        if let [first, .., Stmt::Return { .. }] = arm.as_slice() {
          released |= private(first, unused & !test.reads());
        }
      }
    } else {
      released |= private(statement, unused);
    }
    unused &= !statement.free_registers();
  }
  released
}

fn scope_ladder(
  arms: &mut [(Condition, Vec<Stmt>)],
  tail: &mut Vec<Stmt>,
  mut earlier: Live,
  reservations: ScopeReservations<'_>,
) {
  let mut later = before(tail, Live::EMPTY, Live::EMPTY);
  let mut siblings = Vec::with_capacity(arms.len());
  let mut sibling_nil = nil_initializers(tail);
  for (test, arm) in arms.iter().rev() {
    siblings.push(later);
    sibling_nil |= nil_initializers(arm);
    later |= before(arm, Live::EMPTY, Live::EMPTY);
    earlier |= test.reads();
  }
  for ((_, arm), later) in arms.iter_mut().zip(siblings.into_iter().rev()) {
    let inputs = before(arm, Live::EMPTY, Live::EMPTY);
    scope_arm(arm, earlier | later, sibling_nil, Live::EMPTY, reservations);
    earlier |= inputs;
  }
  scope_arm(tail, earlier, sibling_nil, Live::EMPTY, reservations);
}

fn scope_arm(
  body: &mut Vec<Stmt>,
  outside: Live,
  sibling_nil: Live,
  reusable: Live,
  reservations: ScopeReservations<'_>,
) {
  let sibling_only = sibling_nil & !nil_initializers(body);
  // A clear in a sibling arm cannot release an implicit entry
  // local. Keep its reservation here so evidence of actual reuse,
  // such as a call allocating results in those slots, still wins.
  let reservations = ScopeReservations {
    nil: (reservations.nil & !(sibling_only | reusable)) | reservations.entry,
    ..reservations
  };
  scope_suffix(body, outside, ScopeKind::Arm, reservations);
}

fn assigns_call_results(arm: &[Stmt], slots: Live) -> bool {
  let [Stmt::Set(targets, values)] = arm else {
    return false;
  };
  let [Spread(call)] = values.as_slice() else {
    return false;
  };
  call.frame_base() == slots.iter().last().map(|r| r + 1)
    && targets.len() == slots.count()
    && targets
      .iter()
      .zip(slots.iter())
      .all(|(expr, r)| matches!(expr, RetainedLocal(slot) if *slot == r))
}

fn scope_while(
  setup: &mut Vec<Stmt>,
  test: &mut Condition,
  body: &mut Vec<Stmt>,
  earlier: Live,
  after: SuffixFacts,
  reservations: ScopeReservations<'_>,
) {
  // A while header can include statements leading up to a break.
  // Scope its nested branches before counting the registers that
  // actually reach the test or survive into the rest of the body.
  let branch = |stmt: &Stmt| matches!(stmt, Stmt::If(..) | Stmt::ElseIf(..));
  if setup.iter().any(branch) {
    let outputs = test.reads() | before(body, after.live, after.live);
    let suffix = SuffixFacts::with_live_out(setup, reservations.nil & !reservations.entry, outputs);
    let mut seen = earlier;
    for (stmt, after) in setup.iter_mut().zip(suffix.into_iter().rev()) {
      if branch(stmt) {
        scope_statement(stmt, seen, after, reservations);
      }
      seen |= stmt.free_registers();
    }
  }
  let inputs = setup.iter().fold(test.reads(), |inputs, statement| {
    inputs | statement.free_registers()
  });
  scope_suffix(
    body,
    earlier | after.live | inputs,
    ScopeKind::ConditionalLoop,
    reservations,
  );
  // The call can supply the break test and declare one or more locals
  // for the iteration. The entire result window must be private.
  let released = match setup.as_slice() {
    // An iteration can start by clearing the slots that both arms
    // fill before the break test. Their use by a previous loop does
    // not extend those earlier lifetimes into this one.
    [statement @ Stmt::Set(_, values), Stmt::If(_, yes, no)]
      if reservations.keep_nil_declarations && matches!(values.as_slice(), [Nil]) =>
    {
      statement
        .local_initializer()
        .filter(|slots| {
          slots.count() > 1
            && *slots & test.reads() != Live::EMPTY
            && *slots & (reservations.entry | after.live | reservations.captured) == Live::EMPTY
            && assigns_call_results(yes, *slots)
            && assigns_call_results(no, *slots)
        })
        .unwrap_or_default()
    }
    // A local can be cleared, receive the suffix of a multi-result
    // call and supply the break test. The call starts above the local
    // even if the previous loop used the same register.
    [statement @ Stmt::Set(_, values), Stmt::Set(targets, from)]
      if reservations.keep_nil_declarations && matches!(values.as_slice(), [Nil]) =>
    {
      statement.local_initializer().filter(|slots| {
        *slots & test.reads() != Live::EMPTY
          && *slots & (reservations.entry | after.live | reservations.captured) == Live::EMPTY
          && matches!(from.as_slice(), [Spread(call)] if call.frame_base() == slots.iter().last().map(|r| r + 1))
          && targets.len() >= slots.count()
          && targets.as_slice()[targets.len() - slots.count()..].iter().zip(slots.iter())
            .all(|(target, slot)| matches!(target, RetainedLocal(dst) if *dst == slot))
      }).unwrap_or_default()
    }
    [statement] if reservations.keep_nil_declarations => statement
      .call_initializer()
      .filter(|frame| {
        *frame & test.reads() != Live::EMPTY
          && (frame.count() > 1 || *frame & before(body, Live::EMPTY, Live::EMPTY) != Live::EMPTY)
      })
      .filter(|frame| *frame & (earlier | after.live | reservations.captured) == Live::EMPTY)
      .unwrap_or_default(),
    _ => Live::EMPTY,
  };
  let outside = (earlier | after.surviving_values | reservations.nil) & !released;
  let declarations = plan_declarations(setup, outside, ScopeKind::ConditionalLoop, reservations);
  if setup.is_empty() || (declarations.is_empty() && !matches!(test.expr, Bool(true))) {
    return;
  }
  // Each declaration starts at its initializer and spans the rest of the iteration.
  let mut iteration = std::mem::take(setup);
  let condition = std::mem::replace(test, Condition::synthetic(Bool(true)));
  if !matches!(condition.expr, Bool(true)) {
    // Restore the original break condition, including short-circuit
    // tests whose individual branches were inverted during lifting.
    iteration.push(Stmt::If(
      condition.map_expr(crate::ir::invert_guard),
      vec![Stmt::Break],
      vec![],
    ));
  }
  iteration.append(body);
  apply_declarations(&mut iteration, declarations);
  *body = iteration;
}

fn scope_repeat(
  body: &mut Vec<Stmt>,
  test: &Expr,
  base: &mut Option<usize>,
  outside: Live,
  reservations: ScopeReservations<'_>,
) {
  // A local declared in a repeat body stays visible in the until
  // expression, which can compare it with a value from outside.
  if base.is_none() && (reservations.keep_nil_declarations || matches!(test, Reg(_))) {
    let reserved = outside | reservations.nil | reservations.captured;
    let tested = test.reads() & !reserved;
    let mut earlier = reserved;
    let mut prefix = Some(Live::EMPTY);
    for (index, stmt) in body.iter().enumerate() {
      if tested == Live::EMPTY || earlier & tested & !prefix.unwrap_or_default() != Live::EMPTY {
        break;
      }
      if let Some(init) = stmt.local_initializer() {
        let end = init.iter().last().map(|r| r + 1);
        // A break guard can precede the local read by "until". The
        // next allocation just above it confirms the declaration.
        let next_frame =
          end.is_some() && body.get(index + 1).and_then(super::operand_frame_base) == end;
        // The final call can feed an until comparison directly. Its
        // multiple results still occupy the original callee's slots.
        let final_call =
          index + 1 == body.len() && init.count() > 1 && stmt.call_initializer() == Some(init);
        let fresh = reservations.keep_nil_declarations && (next_frame || final_call);
        // Several leading declarations may contribute to the same
        // until test. The first operand frame bounds the whole group.
        if let Some(slots) = &mut prefix {
          *slots |= init & !earlier;
        }
        let group =
          fresh && tested.count() > 1 && prefix.is_some_and(|slots| tested & !slots == Live::EMPTY);
        if group
          || (index == 0 || fresh)
            && tested & !init == Live::EMPTY
            && init & earlier == Live::EMPTY
            && (reservations.keep_nil_declarations || init == tested)
        {
          *base = end;
          break;
        }
      } else {
        prefix = None;
      }
      earlier |= stmt.free_registers();
    }
  }
  let inputs = test.reads() & !base.map_or(Live::EMPTY, Live::below);
  scope_suffix(
    body,
    outside | inputs,
    ScopeKind::ConditionalLoop,
    reservations,
  );
}

pub(crate) fn count_scoped_nil(body: &[Stmt], counts: &mut [usize; 256]) {
  for stmt in body {
    match stmt {
      Stmt::Locals(slots, scope, ..) => {
        if let Some(init @ Stmt::Set(targets, values)) = scope.first() {
          if matches!(values.as_slice(), [Nil]) && init.local_initializer() == Some(*slots) {
            for target in targets.iter() {
              if let Reg(reg) = target {
                counts[*reg] += 1;
              }
            }
          }
        }
        count_scoped_nil(scope, counts);
      }
      Stmt::If(_, yes, no) | Stmt::While(yes, _, no, ..) => {
        count_scoped_nil(yes, counts);
        count_scoped_nil(no, counts);
      }
      Stmt::ElseIf(arms, tail) => {
        for (_, arm) in arms {
          count_scoped_nil(arm, counts);
        }
        count_scoped_nil(tail, counts);
      }
      Stmt::For(_, _, block, _) | Stmt::Each(_, _, _, block, _) | Stmt::Repeat(block, _, ..) => {
        count_scoped_nil(block, counts);
      }
      _ => {}
    }
  }
}

#[test]
fn captured_bindings_start_after_an_independent_loop_local() {
  let bindings = slot(0) | slot(5);
  for (reusable, bound, split) in [
    (slot(5), K(0), true),
    (Live::EMPTY, K(0), false),
    (slot(5), Reg(5), false),
  ] {
    let write = |r| Stmt::assign(vec![Reg(r)], vec![Nil]);
    let mut body = vec![
      write(0),
      Stmt::For(
        4,
        vec![K(0), bound, K(0)],
        vec![write(5)],
        Box::new(crate::ir::IterationCaptures {
          body_start: 0,
          base: 1,
          label: None,
          shared_close: crate::registers::Registers::EMPTY,
          lexical: Live::EMPTY,
          carried: slot(0),
          reusable,
          live_at_exit: slot(0),
        }),
      ),
      write(5),
    ];
    let mut scope = bindings;
    scope_capture_initializers(&mut scope, &mut body, Live::EMPTY, bindings);
    assert_eq!(scope, if split { slot(0) } else { bindings });
    assert_eq!(
      matches!(&body[2], Stmt::Locals(slots, _, LocalScopeEnd::Shared) if *slots == slot(5)),
      split
    );
  }
}
