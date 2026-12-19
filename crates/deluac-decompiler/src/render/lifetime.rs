//! Plan lexical scope exits where the bytecode reuses the released slots.

mod allocation;
mod iteration_scopes;

use super::{block, branch_arms, LayoutChoice, RegisterFrame};
use crate::bytecode::{fields, Op, Word};
use crate::ir::ReturnSite;
use crate::ir::{Expr, LocalScopeEnd, Node, Stmt};
use crate::pass::Plan;
use crate::registers::{range, slot, Registers};
use allocation::Allocation;
use std::ops::Range;

// A closure keeps the old binding after CLOSE. A later first write can
// declare its own local when neither the bytecode nor the simplified
// continuation needs the value currently in the register. Plan in reverse
// so the renderer can consume each release in statement order.
pub(super) fn released_bindings(n: &Node, body: &[Stmt]) -> Vec<(usize, Registers)> {
  let mut releases = Vec::new();
  if n.optimization != crate::source::OptimizationLevel::Readable {
    return releases;
  }
  let Some(first) = body
    .iter()
    .position(|stmt| matches!(stmt, Stmt::Close { .. }))
  else {
    return releases;
  };
  let reserved = n.cells | Registers::below(n.f.incoming_registers()) | n.local_environments(body);
  let mut live = Registers::EMPTY;
  for (at, stmt) in body.iter().enumerate().skip(first).rev() {
    let step = std::slice::from_ref(stmt);
    // The local scan has no information about non-structured predecessors.
    if Stmt::any_in(step, |s| matches!(s, Stmt::Label(_) | Stmt::Goto { .. })) {
      break;
    }
    if let Stmt::Close {
      slots,
      live_after,
      kind: crate::ir::CloseKind::Scope(_),
      ..
    } = stmt
    {
      if *slots & (live | *live_after | reserved) == Registers::EMPTY
        && !slots
          .iter()
          .any(|r| n.environments.contains(&crate::ir::Capture::Local(r)))
      {
        releases.push((at, *slots));
        continue;
      }
    }
    live = crate::simplify::before(step, live, Registers::ALL);
  }
  releases
}

pub(super) struct ScopeExits<'a> {
  pub steps: Vec<Step<'a>>,
  pub exits: Vec<Range<usize>>,
  pub enclosing: Option<usize>,
}

pub(super) enum LocalBlock<'a> {
  Reordered {
    earlier: Registers,
    prefix: &'a [Stmt],
    suffix: &'a [Stmt],
  },
  InitializedGuard {
    guard: block::Guard<'a>,
    rest: &'a [Stmt],
  },
  Shortened(ScopeExits<'a>),
}

pub(super) struct PlanLocalBlock<'stmt, 'context, 'code> {
  pub statement: &'stmt Stmt,
  pub node: &'context Node<'code>,
  pub scope: &'context super::Scope,
}

impl<'stmt, Choose: FnMut(&Stmt, LayoutChoice) -> bool> Plan<Option<Choose>>
  for PlanLocalBlock<'stmt, '_, '_>
{
  type Output = Option<LocalBlock<'stmt>>;

  fn plan(&self, mut choose: Option<Choose>) -> Self::Output {
    let Self {
      statement,
      node: n,
      scope,
    } = *self;
    let Stmt::Locals(bindings, body, _) = statement else {
      return None;
    };
    if let Some(choose) = &mut choose {
      if let Some((earlier, nested, start)) = earlier_nested_locals(body, *bindings) {
        if choose(statement, LayoutChoice::NestedDeclarationOrder) {
          let (prefix, suffix) = nested.split_at(start);
          return Some(LocalBlock::Reordered {
            earlier,
            prefix,
            suffix,
          });
        }
      }
      if let Some((first, rest)) = body.split_first() {
        if let Some(guard) =
          block::initialized_guard(first, *bindings, n, &scope.register_frame(), |choice| {
            choose(first, choice)
          })
        {
          return Some(LocalBlock::InitializedGuard { guard, rest });
        }
      }
    }
    let outer = scope.locals | n.cells;
    // A known end is an upper bound for this scope. A later pass
    // can expose an earlier reuse by folding a field receiver.
    if pinned(*bindings, body, outer, n.captured) {
      return None;
    }
    let mut steps = block_steps(body, *bindings, outer, n.captured);
    // Shortening the block also closes locals placed here by the enclosing
    // declaration plan. Check their uses before moving the end of the block.
    for step in &mut steps {
      if let Some(stmt) = step.statement().filter(|stmt| scope.initializes_here(stmt)) {
        step.bindings |= stmt.local_initializer().unwrap_or_default();
      }
    }
    select_exits(steps, n, outer, LayoutChoice::ShortenScope, choose).map(LocalBlock::Shortened)
  }
}

pub(super) struct PlanPrototypeEntry<'stmt, 'context, 'code> {
  pub body: &'stmt [Stmt],
  pub node: &'context Node<'code>,
  pub locals: Registers,
  pub iteration_scopes: bool,
}

impl<'stmt, Choose: FnMut(&Stmt, LayoutChoice) -> bool> Plan<Option<Choose>>
  for PlanPrototypeEntry<'stmt, '_, '_>
{
  type Output = (Registers, Option<ScopeExits<'stmt>>);

  fn plan(&self, mut choose: Option<Choose>) -> Self::Output {
    let Self {
      body,
      node: n,
      locals,
      iteration_scopes,
    } = *self;
    let mut entry = n.entry_locals;
    let outer = locals | n.cells;
    if let Some(choose) = &mut choose {
      if let Some(slots) = entry_return_locals(body, n, locals | entry) {
        if choose(&body[0], LayoutChoice::EntryReturnLocals) {
          entry |= slots;
        }
      }
      if iteration_scopes {
        if let Some(steps) =
          (iteration_scopes::PlanIterationScopes { entry, outer }).plan((body, &mut *choose))
        {
          let plan = select_exits(
            steps,
            n,
            outer,
            LayoutChoice::ShortenIterationScope,
            Some(choose),
          );
          if plan.is_some() {
            return (entry, plan);
          }
        }
      }
    }
    // A shortened lifetime elsewhere in the function must not hoist
    // nested declarations into the enclosing register frame.
    let mut pending = PendingDeclarations::default();
    let steps = prototype_steps(body, entry, outer, |index, needed| {
      if needed == Registers::EMPTY || !has_block_locals(&body[index]) {
        return DeclarationPlan::new(needed);
      }
      PlanDeclarations {
        body,
        index,
        needed,
        register_count: usize::from(n.f.signature.stack),
      }
      .plan((&mut pending, |_| false))
    });
    let mut plan = select_exits(steps, n, outer, LayoutChoice::ShortenScope, choose);
    // A final CLOSE can surround several disjoint scopes. Use only
    // declarations that survive those inner exits to find its start.
    if let (Some(block), Some(base)) = (&mut plan, n.return_scope) {
      if let Some(start) = enclosing_return_scope(block, base, outer) {
        if block.exits.last().is_some_and(|exit| start < exit.end) {
          block.enclosing = Some(start);
        } else {
          block.exits.push(start..block.steps.len());
        }
        return (entry, plan);
      }
    }
    // A shortened block may be followed by another local whose scope
    // also ends before the implicit return. Its register is free at
    // that return even if no subsequent instruction reuses it.
    if let (Some(plan), Some(level)) = (&mut plan, n.f.final_local_count()) {
      let end = plan.steps.len();
      let last = plan.exits.last().map_or(0, |r| r.end);
      let released = !Registers::below(level);
      if outer & released == Registers::EMPTY {
        if let Some(start) = scope_start(&plan.steps[last..], released) {
          plan.exits.push(last + start..end);
        }
      }
    }
    (entry, plan)
  }
}

fn enclosing_return_scope(
  plan: &ScopeExits<'_>,
  base: usize,
  mut bound: Registers,
) -> Option<usize> {
  let mut at = 0;
  let mut exits = plan.exits.iter().peekable();
  while let Some(step) = plan.steps.get(at) {
    if let Some(exit) = exits.next_if(|exit| exit.start == at) {
      at = exit.end;
      continue;
    }
    if step.bindings.contains(base) {
      return (bound == Registers::below(base)).then_some(at);
    }
    bound |= step.bindings;
    at += 1;
  }
  None
}

fn select_exits<'a>(
  mut steps: Vec<Step<'a>>,
  n: &Node,
  mut outer: Registers,
  layout: impl Fn(usize) -> LayoutChoice,
  mut choose: Option<impl FnMut(&Stmt, LayoutChoice) -> bool>,
) -> Option<ScopeExits<'a>> {
  let mut exits = Vec::new();
  let mut split = Vec::new();
  let mut last_end = 0;
  let mut bound = outer;
  let stack = Registers::below(usize::from(n.f.signature.stack));
  for end in 0..steps.len() {
    if let Some(anchor) = steps[end].statement() {
      let available = bound & !outer & stack;
      let next = steps.get(end + 1).and_then(Step::statement);
      let Allocation {
        mut candidates,
        mut confirmed,
      } = Allocation::at(anchor, next, n, available, choose.is_some());
      if confirmed.is_none() && available != Registers::EMPTY {
        if let Some(base) = replaced_result_group(&steps[last_end..end], &steps[end..], available) {
          confirmed = Some(base);
          candidates |= slot(base);
        }
      }
      for base in candidates.iter() {
        let released = bound & !Registers::below(base);
        if released & outer != Registers::EMPTY {
          continue;
        }
        let Some(offset) = scope_start(&steps[last_end..end], released) else {
          continue;
        };
        let Some(rebindings) = plan_rebindings(&steps[end..], released) else {
          continue;
        };
        let start = last_end + offset;
        let choice = layout(base);
        let automatic = matches!(choice, LayoutChoice::ShortenScope(_))
          && steps[start].introduces_locals(released, anchor)
          && confirmed == Some(base);
        let change = choose.as_mut().is_some_and(|choose| choose(anchor, choice));
        if automatic != change {
          // Lua can combine adjacent nil declarations across a do
          // boundary. Keep the lower slots in the enclosing block.
          let keep = steps[start].bindings & !released;
          if keep != Registers::EMPTY {
            steps[start].bindings &= released;
            steps[start].source = &[];
            split.push((start, keep));
          }
          // A goto from before this new scope must still see the
          // label. A terminal label does not use any of its bindings.
          let mut exit = end;
          while exit > start && matches!(steps[exit - 1].statement(), Some(Stmt::Label(_))) {
            exit -= 1;
          }
          exits.push(start + split.len()..exit + split.len());
          last_end = end;
          bound &= !released;
          // An earlier binding cannot move inside a later, disjoint scope.
          outer = bound;
          for (offset, plan) in rebindings {
            let step = &mut steps[end + offset];
            step.bindings = plan.slots;
            step.initializers.extend(plan.initializers);
          }
          break;
        }
      }
    }
    bound |= steps[end].bindings;
  }
  // Insert after planning so the indices of later anchors stay stable.
  for (start, bindings) in split.into_iter().rev() {
    steps.insert(
      start,
      Step {
        bindings,
        source: &[],
        initializers: Vec::new(),
      },
    );
  }
  (!exits.is_empty()).then_some(ScopeExits {
    steps,
    exits,
    enclosing: None,
  })
}

pub(super) fn local_initializers(
  body: &[Stmt],
  slots: Registers,
  n: &Node,
  choose: impl FnOnce(&Stmt, LayoutChoice) -> bool,
) -> usize {
  let Some(first) = body.first() else { return 0 };
  // A recovered lexical binding can hold a recursive local function
  // even on a compiler that can store a closure into an existing slot.
  let function = n.readable_syntax() && first.closure_initializer().is_some();
  if (function || first.local_initializer() == Some(slots)) && n.can_initialize(first, slots) {
    return 1;
  }
  if let Some(initializers) = sequential_literal_initializers(body, slots) {
    return initializers;
  }
  sequential_call_initializers(body, slots)
    .filter(|_| !choose(first, LayoutChoice::PredeclareCallResults))
    .map_or(0, <[Stmt]>::len)
}

fn sequential_literal_initializers(body: &[Stmt], bindings: Registers) -> Option<usize> {
  let count = bindings.count();
  let initializers = body.get(..count)?;
  let first = bindings.iter().next()?;
  (bindings == range(first, first + count)
    && initializers
      .iter()
      .zip(first..first + count)
      .all(|(stmt, slot)| stmt.literal_initializer() == Some(slot)))
  .then_some(count)
}

pub(super) enum ScopeStep<'a> {
  Guard(block::Guard<'a>),
  Statement {
    statement: Option<&'a Stmt>,
    inline: bool,
  },
}

impl<'a> Step<'a> {
  fn statement(&self) -> Option<&'a Stmt> {
    self.source.first()
  }

  // A group can use only statements that stayed in this scope. A
  // split declaration or a nested binding needs its own rendering step.
  pub fn initializer_body(&self, following: &[Self]) -> Option<&'a [Stmt]> {
    let count = match self.statement()? {
      Stmt::If(..) if self.initializers.is_empty() && self.bindings.count() == 1 => 0,
      Stmt::Set(..) if self.nil_declaration() => self.bindings.count(),
      _ => return None,
    };
    let body = self.source.get(..=count)?;
    let adjacent = following
      .get(..count)?
      .iter()
      .zip(&body[1..])
      .all(|(step, stmt)| {
        step.bindings == Registers::EMPTY
          && step.initializers.is_empty()
          && step
            .statement()
            .is_some_and(|next| std::ptr::eq(next, stmt))
      });
    adjacent.then_some(body)
  }

  fn introduces_locals(&self, released: Registers, anchor: &Stmt) -> bool {
    match self.statement() {
      Some(Stmt::Set(..)) => true,
      // Lua 5.1 can omit nil initialization at function entry.
      None => {
        matches!(anchor, Stmt::Set(_, values) if matches!(values.as_slice(), [Expr::Nil]))
          || matches!(anchor, Stmt::If(test, ..) if test.temporary_base() == released.iter().next())
          || anchor
            .call_initializer()
            .is_some_and(|frame| frame & released == released)
      }
      // Both arms must initialize the same local before it is read.
      Some(Stmt::If(_, yes, no)) => matches!((yes.as_slice(), no.as_slice()),
        ([a], [b]) if a.local_initializer() == Some(released) && b.local_initializer() == Some(released)),
      _ => false,
    }
  }

  fn nil_declaration(&self) -> bool {
    self.initializers.is_empty()
      && self.statement().is_none_or(|stmt| {
        stmt.local_initializer() == Some(self.bindings)
          && matches!(stmt, Stmt::Set(_, values) if matches!(values.as_slice(), [Expr::Nil]))
      })
  }

  pub fn plan(
    &self,
    n: &Node,
    frame: &RegisterFrame,
    mut choose: impl FnMut(&Stmt, LayoutChoice) -> bool,
  ) -> ScopeStep<'a> {
    let bindings = self.bindings;
    if let Some(stmt) = self.statement() {
      if let Some(guard) =
        block::initialized_guard(stmt, bindings, n, frame, |choice| choose(stmt, choice))
      {
        return ScopeStep::Guard(guard);
      }
    }
    let inline = self
      .statement()
      .is_some_and(|stmt| n.can_initialize(stmt, bindings));
    ScopeStep::Statement {
      statement: self.statement(),
      inline,
    }
  }
}

/// The declarations in this statement's enclosing block and the
/// initializers that introduce their own nested bindings.
pub(super) struct DeclarationPlan {
  pub slots: Registers,
  pub initializers: Vec<*const Stmt>,
}

impl DeclarationPlan {
  pub fn new(slots: Registers) -> Self {
    Self {
      slots,
      initializers: Vec::new(),
    }
  }

  fn place(&mut self, slots: Registers, initializers: Vec<*const Stmt>) {
    self.slots &= !slots;
    self.initializers.extend(initializers);
  }
}

/// Later branches may continue a register's lifetime in distinct bindings.
#[derive(Default)]
pub(super) struct PendingDeclarations {
  rebindings: Vec<BranchRebinding>,
}

pub(super) fn has_block_locals(stmt: &Stmt) -> bool {
  matches!(
    stmt,
    Stmt::If(..)
      | Stmt::ElseIf(..)
      | Stmt::Locals(..)
      | Stmt::For(..)
      | Stmt::Each(..)
      | Stmt::While(..)
      | Stmt::Repeat(..)
  )
}

pub(super) struct PlanDeclarations<'stmt> {
  pub body: &'stmt [Stmt],
  pub index: usize,
  pub needed: Registers,
  pub register_count: usize,
}

impl<Choose: FnMut(LayoutChoice) -> bool> Plan<(&mut PendingDeclarations, Choose)>
  for PlanDeclarations<'_>
{
  type Output = DeclarationPlan;

  fn plan(&self, (pending, mut select): (&mut PendingDeclarations, Choose)) -> Self::Output {
    let Self {
      body,
      index,
      needed,
      register_count,
    } = *self;
    let statement = &body[index];
    let following = &body[index + 1..];
    let mut plan = DeclarationPlan::new(needed);
    pending.rebindings.retain(|binding| {
      if binding.index == index {
        plan.slots &= !binding.slots;
        plan.initializers.extend(&binding.initializers);
        false
      } else {
        true
      }
    });
    for (find, choice) in [
      (
        reused_locals as fn(&Stmt, &[Stmt], Registers) -> _,
        LayoutChoice::ReuseLocals,
      ),
      (branch_locals, LayoutChoice::BranchLocals),
      (iteration_locals, LayoutChoice::IterationLocals),
    ] {
      if let Some((slots, initializers)) = find(statement, following, plan.slots) {
        let call_results =
          choice == LayoutChoice::ReuseLocals && branch_call_results(statement, slots);
        // Keep the enclosing declaration as a solver alternative.
        if call_results || has_block_locals(statement) != select(choice) {
          plan.place(slots, initializers);
        }
      }
    }
    let candidates = plan.slots;
    for dst in (0..register_count).filter(|&dst| candidates.contains(dst)) {
      let binding = slot(dst);
      if let Some((initializers, mut later)) = branch_rebindings(statement, following, binding) {
        // Lua can omit a nil initialization at function entry. Only split
        // such a slot by default when the initializer allocates there.
        let local = index > 0 || branch_allocates_at(statement, dst);
        if local != select(LayoutChoice::RebindBranchLocal(dst)) {
          plan.place(binding, initializers);
          for binding in &mut later {
            binding.index += index + 1;
          }
          pending.rebindings.extend(later);
        }
      }
    }
    plan
  }
}

/// Find the registers whose first use in a block is an unconditional local
/// initializer. A parallel initializer must introduce all its targets.
fn first_initializers(
  body: &[Stmt],
  slots: Registers,
) -> impl Iterator<Item = (*const Stmt, Registers)> + '_ {
  body
    .iter()
    .scan(slots, |unseen, stmt| {
      let initialized = stmt
        .local_initializer()
        .filter(|targets| *targets & !*unseen == Registers::EMPTY);
      *unseen &= !stmt.free_registers();
      Some(initialized.map(|slots| (std::ptr::from_ref(stmt), slots)))
    })
    .flatten()
}

// A call producing multiple locals starts at the first result. Hoisting
// their declarations would allocate the call above its original frame.
fn branch_call_results(stmt: &Stmt, slots: Registers) -> bool {
  let Stmt::If(_, yes, no) = stmt else {
    return false;
  };
  let Some(Stmt::Set(targets, values)) = yes.first() else {
    return false;
  };
  let [Expr::Call(_, _, base) | Expr::Method(_, _, _, base)] = values.as_slice() else {
    return false;
  };
  no.is_empty()
    && targets.len() > 1
    && targets
      .iter()
      .enumerate()
      .all(|(i, target)| matches!(target, Expr::Reg(r) if *r == base + i && slots.contains(*r)))
}

fn reused_locals(
  stmt: &Stmt,
  following: &[Stmt],
  needed: Registers,
) -> Option<(Registers, Vec<*const Stmt>)> {
  if needed == Registers::EMPTY {
    return None;
  }
  if let Stmt::Locals(slots, body, _) = stmt {
    // Closing a captured scope can also release uncaptured locals.
    // A later independent initializer can give their slots new bindings.
    let rebound = first_initializers(following, needed)
      .fold(Registers::EMPTY, |slots, (_, binding)| slots | binding);
    // Higher slots with no live value at the exit can also be local.
    // Their next initializers may be inside another block.
    let higher = needed & !Registers::below(slots.iter().next()?);
    let nested = higher & !crate::simplify::before(following, Registers::EMPTY, Registers::ALL);
    return scope_rebindings(body, rebound | nested);
  }
  let reads = |values: &[Expr]| {
    values
      .iter()
      .fold(Registers::EMPTY, |slots, value| slots | value.reads())
  };
  let (blocks, header) = match stmt {
    Stmt::If(..) | Stmt::ElseIf(..) => {
      let (arms, tail) = branch_arms(stmt);
      let header = arms
        .iter()
        .fold(Registers::EMPTY, |live, (test, _)| live | test.reads());
      (
        arms.into_iter().map(|(_, arm)| arm).chain([tail]).collect(),
        header,
      )
    }
    Stmt::For(index, bounds, body, _) => (
      vec![body.as_slice()],
      reads(bounds) | Registers::below(index + 1),
    ),
    Stmt::Each(index, count, bounds, body, _) => (
      vec![body.as_slice()],
      reads(bounds) | Registers::below(index + count),
    ),
    Stmt::While(setup, test, body, _) if setup.is_empty() => (vec![body.as_slice()], test.reads()),
    Stmt::Repeat(body, test, None, _) => (vec![body.as_slice()], test.reads()),
    _ => return None,
  };
  // A later local can reuse the register only after the block's binding
  // has gone out of scope. Keep registers read or captured by the header
  // or captured inside the block.
  let available = needed & !(header | crate::simplify::captures(std::slice::from_ref(stmt)));
  let rebound = first_initializers(following, available)
    .fold(Registers::EMPTY, |rebound, (_, slots)| rebound | slots);
  // A later declaration can reuse just one result of a parallel
  // initializer. Include the other results if no following path reads
  // them, and require each arm to introduce all the slots it uses.
  if rebound != Registers::EMPTY && matches!(stmt, Stmt::If(..) | Stmt::ElseIf(..)) {
    let slots = if available == rebound {
      rebound
    } else {
      available & !crate::simplify::before(following, Registers::EMPTY, Registers::ALL)
    };
    let mut sites = Vec::new();
    if branch_initializer_sites(stmt, slots, &mut sites) && !sites.is_empty() {
      return Some((slots, sites));
    }
  }
  scoped_initializers(blocks, rebound)
}

fn branch_locals(
  stmt: &Stmt,
  following: &[Stmt],
  needed: Registers,
) -> Option<(Registers, Vec<*const Stmt>)> {
  if needed == Registers::EMPTY || !matches!(stmt, Stmt::If(..) | Stmt::ElseIf(..)) {
    return None;
  }
  let (arms, tail) = branch_arms(stmt);
  let used_outside = following.iter().fold(Registers::EMPTY, |slots, stmt| {
    slots | stmt.free_registers()
  });
  let used_outside = arms
    .iter()
    .fold(used_outside, |slots, (test, _)| slots | test.reads());
  // A capture also belongs to the branch when its slot is initialized
  // there and has no binding in the conditions or following statements.
  let available = needed & !used_outside;
  scoped_initializers(
    arms.into_iter().map(|(_, arm)| arm).chain([tail]),
    available,
  )
  // An arm can already contain a scope for its earlier declarations.
  // Follow those scopes to find initializers for the remaining slots.
  .or_else(|| scope_rebindings(std::slice::from_ref(stmt), available))
}

fn scoped_initializers<'a>(
  blocks: impl IntoIterator<Item = &'a [Stmt]>,
  slots: Registers,
) -> Option<(Registers, Vec<*const Stmt>)> {
  if slots == Registers::EMPTY {
    return None;
  }
  let mut placed = Vec::new();
  for block in blocks {
    let used = block
      .iter()
      .fold(Registers::EMPTY, |used, stmt| used | stmt.free_registers())
      & slots;
    let mut initialized = Registers::EMPTY;
    for (site, slots) in first_initializers(block, used) {
      initialized |= slots;
      placed.push(site);
    }
    if initialized != used {
      return None;
    }
  }
  (!placed.is_empty()).then_some((slots, placed))
}

pub(super) struct Step<'a> {
  pub bindings: Registers,
  // Retain the source suffix so the declaration planner can inspect a
  // whole initializer. An empty slice reserves slots without a write.
  source: &'a [Stmt],
  pub initializers: Vec<*const Stmt>,
}

fn entry_return_locals(body: &[Stmt], n: &Node, declared: Registers) -> Option<Registers> {
  let first_free = declared.count();
  if n.f.signature.varargs.is_variadic()
    || n.cells != Registers::EMPTY
    || declared != Registers::below(first_free)
    || !matches!(body.first(), Some(Stmt::If(..)))
  {
    return None;
  }

  let base = body
    .iter()
    .take_while(|stmt| stmt.free_registers() & !declared == Registers::EMPTY)
    .find_map(|stmt| {
      let Stmt::If(_, yes, no) = stmt else {
        return None;
      };
      [(yes, no), (no, yes)].into_iter().find_map(|(arm, other)| {
        let [Stmt::Return {
          site: Some(ReturnSite { base, .. }),
          values,
        }] = arm.as_slice()
        else {
          return None;
        };
        (other.is_empty()
          && matches!(
            values.as_slice(),
            [value] if value.arithmetic_operands().is_some()
          ))
        .then_some(*base)
      })
    })?;
  let slots = range(first_free, base);
  if slots == Registers::EMPTY || slots & n.captured != Registers::EMPTY {
    return None;
  }
  let first_use = body
    .iter()
    .find(|stmt| stmt.free_registers() & !declared != Registers::EMPTY)?;
  let needed = first_use.free_registers() & !declared;
  // The guarded return already computes into a higher temporary. A later
  // assignment into both existing and new locals would otherwise trigger
  // a nil declaration at that point, after the original slot reservation.
  matches!(first_use, Stmt::Set(targets, _)
    if slots == needed && targets.iter().any(|target| matches!(target,
      Expr::Reg(r) | Expr::RetainedLocal(r) if declared.contains(*r))))
  .then_some(slots)
}

fn prototype_steps(
  body: &[Stmt],
  entry: Registers,
  outer: Registers,
  mut plan: impl FnMut(usize, Registers) -> DeclarationPlan,
) -> Vec<Step<'_>> {
  let mut bound = outer | entry;
  let entry = (entry != Registers::EMPTY).then_some(Step {
    bindings: entry,
    source: &[],
    initializers: Vec::new(),
  });
  entry
    .into_iter()
    .chain(body.iter().enumerate().map(|(index, stmt)| {
      let declaration = plan(index, stmt.free_registers() & !bound);
      bound |= declaration.slots;
      Step {
        bindings: declaration.slots,
        source: &body[index..],
        initializers: declaration.initializers,
      }
    }))
    .collect()
}

// A closure in another scope may use the same register for a
// different binding. Only captures of this binding pin its lifetime.
fn pinned(slots: Registers, body: &[Stmt], outer: Registers, captured: Registers) -> bool {
  slots & outer != Registers::EMPTY
    || slots & captured != Registers::EMPTY
      && crate::simplify::captures(body) & slots != Registers::EMPTY
}

pub(super) fn scope_layers(
  mut body: &[Stmt],
  mut locals: Registers,
  outer: Registers,
  captured: Registers,
) -> Vec<(Registers, &[Stmt])> {
  let mut scopes = Vec::new();
  while let Some((Stmt::Locals(slots, inner, end), prefix)) = body.split_last() {
    if *end == LocalScopeEnd::BeforeReuse || pinned(*slots, inner, outer, captured) {
      break;
    }
    scopes.push((locals, prefix));
    locals = *slots;
    body = inner;
  }
  scopes.push((locals, body));
  scopes
}

fn block_steps(
  body: &[Stmt],
  bindings: Registers,
  outer: Registers,
  captured: Registers,
) -> Vec<Step<'_>> {
  let mut steps = Vec::new();
  for (slots, mut body) in scope_layers(body, bindings, outer, captured) {
    if slots != Registers::EMPTY {
      let source = if body.first().and_then(Stmt::local_initializer) == Some(slots) {
        let group = body;
        body = &body[1..];
        group
      } else {
        &[]
      };
      steps.push(Step {
        bindings: slots,
        source,
        initializers: Vec::new(),
      });
    }
    steps.extend((0..body.len()).map(|index| Step {
      bindings: Registers::EMPTY,
      source: &body[index..],
      initializers: Vec::new(),
    }));
  }
  steps
}

// Delay the declaration until its entire group is initialized. The prefix
// can reuse these slots for temporaries. A read, capture or partial write
// before the initializer requires the original enclosing scope.
pub(super) fn deferred_initializer(body: &[Stmt], bindings: Registers) -> Option<usize> {
  let first_use = body
    .iter()
    .position(|stmt| stmt.free_registers() & bindings != Registers::EMPTY)?;
  (first_use > 0 && body[first_use].local_initializer() == Some(bindings)).then_some(first_use)
}

fn sequential_call_initializers(body: &[Stmt], bindings: Registers) -> Option<&[Stmt]> {
  let count = bindings.count();
  if count < 2 {
    return None;
  }
  let initializers = body.get(..count)?;
  let first = (0..256).find(|&slot| bindings.contains(slot))?;
  // Each call uses the next free slot as its result and only reads
  // bindings already available when that declaration begins.
  (bindings == range(first, first + count)
    && initializers.iter().zip(first..first + count).all(|(stmt, slot)| {
      matches!(stmt, Stmt::Set(to, from)
        if to.as_slice() == [Expr::Reg(slot)]
          && matches!(from.as_slice(), [value @ (Expr::Call(_, _, base) | Expr::Method(_, _, _, base))]
            if *base == slot && value.reads() & !Registers::below(slot) == Registers::EMPTY))
    }))
  .then_some(initializers)
}

fn earlier_nested_locals(
  body: &[Stmt],
  bindings: Registers,
) -> Option<(Registers, &[Stmt], usize)> {
  let [Stmt::Locals(earlier, nested, _)] = body else {
    return None;
  };
  let first = (0..256).find(|&reg| bindings.contains(reg))?;
  if *earlier & !Registers::below(first) != Registers::EMPTY
    || nested.first()?.local_initializer() != Some(*earlier)
  {
    return None;
  }
  // The two scopes end together. The inner declaration can supply the
  // lower slots before the outer binding is initialized or captured.
  let start = nested
    .iter()
    .position(|stmt| stmt.free_registers() & bindings != Registers::EMPTY)?;
  (start > 0 && nested[start].local_initializer() == Some(bindings))
    .then_some((*earlier, nested, start))
}

struct BranchRebinding {
  pub index: usize,
  pub slots: Registers,
  pub initializers: Vec<*const Stmt>,
}

fn branch_initializer_sites(stmt: &Stmt, binding: Registers, sites: &mut Vec<*const Stmt>) -> bool {
  let (arms, tail) = branch_arms(stmt);
  !arms.is_empty()
    && arms
      .iter()
      .all(|(test, _)| test.reads() & binding == Registers::EMPTY)
    && arms
      .into_iter()
      .map(|(_, arm)| arm)
      .chain([tail])
      .all(|arm| lexical_initializer_sites(arm, binding, Registers::EMPTY, sites))
}

fn lexical_initializer_sites(
  body: &[Stmt],
  mut pending: Registers,
  nested: Registers,
  sites: &mut Vec<*const Stmt>,
) -> bool {
  for stmt in body {
    let used = stmt.free_registers() & pending;
    let Some(first) = used.iter().next() else {
      continue;
    };
    // Keep parallel declarations intact. A call can reuse lower slots
    // only when they belong to an earlier scope inside this same arm.
    let reuses_nested = nested != Registers::EMPTY
      && stmt.call_initializer().is_some_and(|slots| {
        slots & !Registers::below(first) == used && slots & !(nested | used) == Registers::EMPTY
      });
    if stmt.local_initializer() == Some(used) || reuses_nested {
      sites.push(std::ptr::from_ref(stmt));
      pending &= !used;
      if pending == Registers::EMPTY {
        return true;
      }
      continue;
    }
    // A conditional can use its own local. Another use after that
    // conditional must initialize a new binding before reading it.
    let initialized = match stmt {
      Stmt::Locals(slots, body, _) => lexical_initializer_sites(body, used, nested | *slots, sites),
      // A loop can use a previous block's slots as scratch in
      // the condition and then declare fresh locals in the body.
      Stmt::Repeat(body, test, ..) => {
        used & test.reads() == Registers::EMPTY
          && lexical_initializer_sites(body, used, Registers::EMPTY, sites)
      }
      Stmt::While(setup, test, body, _) if setup.is_empty() => {
        used & test.reads() == Registers::EMPTY
          && lexical_initializer_sites(body, used, Registers::EMPTY, sites)
      }
      Stmt::For(..) | Stmt::Each(..) => iteration_body(stmt).is_some_and(|(body, occupied)| {
        used & occupied == Registers::EMPTY
          && lexical_initializer_sites(body, used, Registers::EMPTY, sites)
      }),
      _ => branch_initializer_sites(stmt, used, sites),
    };
    if !initialized {
      return false;
    }
  }
  true
}

fn branch_allocates_at(stmt: &Stmt, dst: usize) -> bool {
  let (arms, tail) = branch_arms(stmt);
  arms
    .into_iter()
    .map(|(_, arm)| arm)
    .chain([tail])
    .any(|mut body| loop {
      match body.iter().find(|stmt| stmt.free_registers().contains(dst)) {
        Some(Stmt::Locals(_, nested, _)) => body = nested,
        Some(Stmt::Set(to, from)) if to.as_slice() == [Expr::Reg(dst)] => {
          return matches!(from.as_slice(), [
            Expr::Call(.., base) | Expr::Method(.., base)
            | Expr::Table { base, .. } | Expr::Closure { base, .. }
          ] if *base == dst);
        }
        _ => return false,
      }
    })
}

fn branch_rebindings(
  stmt: &Stmt,
  following: &[Stmt],
  binding: Registers,
) -> Option<(Vec<*const Stmt>, Vec<BranchRebinding>)> {
  let mut initializers = Vec::new();
  if !branch_initializer_sites(stmt, binding, &mut initializers) {
    return None;
  }
  let mut later = Vec::new();
  for (index, branch) in following.iter().enumerate() {
    if branch.free_registers() & binding == Registers::EMPTY {
      continue;
    }
    // A direct initializer introduces a local for the rest of the
    // enclosing block through the renderer's ordinary declaration path.
    if branch.local_initializer() == Some(binding) {
      return (!initializers.is_empty()).then_some((initializers, later));
    }
    let mut sites = Vec::new();
    if !branch_initializer_sites(branch, binding, &mut sites) {
      return None;
    }
    later.push(BranchRebinding {
      index,
      slots: binding,
      initializers: sites,
    });
  }
  (!later.is_empty()).then_some((initializers, later))
}

fn scope_rebindings(body: &[Stmt], candidates: Registers) -> Option<(Registers, Vec<*const Stmt>)> {
  let mut bindings = Registers::EMPTY;
  let mut initializers = Vec::new();
  // Nested blocks can introduce several slots in a single initializer.
  // Keep the whole set together whenever all its uses are accounted for.
  if candidates != Registers::EMPTY
    && lexical_initializer_sites(body, candidates, Registers::EMPTY, &mut initializers)
    && !initializers.is_empty()
  {
    return Some((candidates, initializers));
  }
  initializers.clear();
  // Fall back to independent declarations for the unambiguous subsets.
  for (site, slots) in first_initializers(body, candidates) {
    initializers.push(site);
    bindings |= slots;
  }
  for register in (candidates & !bindings).iter() {
    let binding = slot(register);
    let start = initializers.len();
    if lexical_initializer_sites(body, binding, Registers::EMPTY, &mut initializers)
      && initializers.len() > start
    {
      bindings |= binding;
    } else {
      initializers.truncate(start);
    }
  }
  (!initializers.is_empty()).then_some((bindings, initializers))
}

fn iteration_locals(
  stmt: &Stmt,
  following: &[Stmt],
  needed: Registers,
) -> Option<(Registers, Vec<*const Stmt>)> {
  if needed == Registers::EMPTY {
    return None;
  }
  let (body, occupied) = iteration_body(stmt)?;
  let occupied = following
    .iter()
    .fold(occupied, |used, stmt| used | stmt.free_registers());
  // Every use must follow an initializer inside the iteration or one
  // of its own branches.
  scope_rebindings(body, needed & !occupied)
}

fn iteration_body(stmt: &Stmt) -> Option<(&[Stmt], Registers)> {
  let (first_free, bounds, body) = match stmt {
    Stmt::For(first, bounds, body, _) => (first + 1, bounds, body),
    Stmt::Each(first, count, bounds, body, _) => (first + count, bounds, body),
    _ => return None,
  };
  let occupied = bounds
    .iter()
    .fold(Registers::below(first_free), |used, value| {
      used | value.reads()
    });
  Some((body, occupied))
}

pub(super) fn while_assignment<'a>(
  stmt: &'a Stmt,
  register: usize,
  code: &[Word],
) -> Option<(&'a Expr, &'a [Stmt])> {
  let Stmt::While(setup, condition, body, None) = stmt else {
    return None;
  };
  let [Stmt::Locals(slots, body, LocalScopeEnd::Inferred)] = body.as_slice() else {
    return None;
  };
  let Some(Stmt::Set(to, from)) = body.first() else {
    return None;
  };
  let ([Expr::Reg(dst)], [call @ (Expr::Call(_, _, base) | Expr::Method(_, _, _, base))]) =
    (to.as_slice(), from.as_slice())
  else {
    return None;
  };
  if !setup.is_empty()
    || *slots != slot(register)
    || condition.reads().contains(register)
    || *dst != register
    || *base != register + 1
    || call.reads().contains(register)
  {
    return None;
  }
  // The call produces a result above the tested local, then assigns
  // back to it. A new iteration local would use the lower call base.
  let &[call, copy] = to.instructions(code)?.last_chunk()?;
  (matches!(fields(call), (Op::Call, base, _, 2, _) if base == register + 1)
    && matches!(fields(copy), (Op::Move, dst, src, ..) if dst == register && src == register + 1))
  .then_some((condition, body))
}

// Every use after the proposed exit must refer to a new binding. A local
// declared inside an arm or a nested block ends there, so the slot remains
// available until an unconditional declaration in the enclosing block.
fn plan_rebindings(
  body: &[Step<'_>],
  mut released: Registers,
) -> Option<Vec<(usize, DeclarationPlan)>> {
  let mut placements = Vec::new();
  let mut frame = released;
  for (index, step) in body.iter().enumerate() {
    released &= !step.bindings;
    if released == Registers::EMPTY {
      break;
    }
    let Some(stmt) = step.statement() else {
      continue;
    };
    let used = stmt.free_registers() & released;
    if used == Registers::EMPTY {
      continue;
    }
    if matches!(
      stmt,
      Stmt::Locals(..)
        | Stmt::If(..)
        | Stmt::ElseIf(..)
        | Stmt::For(..)
        | Stmt::Each(..)
        | Stmt::While(..)
        | Stmt::Repeat(..)
    ) {
      let mut nested = DeclarationPlan::new(step.bindings);
      if !lexical_initializer_sites(
        std::slice::from_ref(stmt),
        used,
        Registers::EMPTY,
        &mut nested.initializers,
      ) || nested.initializers.is_empty()
      {
        // An arm can declare a group spanning both a released slot
        // and fresh higher slots. Remove the enclosing declarations
        // only when every subsequent use also starts a new binding.
        nested = DeclarationPlan::new(Registers::EMPTY);
        if step.bindings == Registers::EMPTY
          || !lexical_initializer_sites(
            std::slice::from_ref(stmt),
            used | step.bindings,
            Registers::EMPTY,
            &mut nested.initializers,
          )
          || nested.initializers.is_empty()
        {
          return None;
        }
        released |= step.bindings;
        frame |= step.bindings;
      }
      placements.push((index, nested));
      continue;
    }
    // A declaration can combine released slots with fresh bindings,
    // provided they account for every target of the initializer.
    if stmt.local_initializer() != Some(used | step.bindings) {
      // A shorter declaration may have already reused the first
      // slot of a later call's result group. Require a fresh call
      // frame covering all remaining uses of the original bindings.
      let results = match stmt {
        // LOADNIL can clear the tail of a previous binding and
        // declare several more locals with the same instruction.
        Stmt::Set(_, values) if matches!(values.as_slice(), [Expr::Nil]) => {
          stmt.local_initializer()?
        }
        _ => stmt.call_initializer()?,
      };
      if results & !(frame | step.bindings) != Registers::EMPTY
        || used & !results != Registers::EMPTY
      {
        return None;
      }
    }
    placements.push((index, DeclarationPlan::new(used | step.bindings)));
    released &= !used;
  }
  Some(placements)
}

// A call or a nil declaration can initialize a whole group of locals.
// A full clear or a later allocation inside that group can identify
// the boundary for all the previous bindings.
fn replaced_result_group(
  prior: &[Step<'_>],
  following: &[Step<'_>],
  available: Registers,
) -> Option<usize> {
  let statement = following.first()?.statement()?;
  let initial = statement.local_initializer()?;
  let first = initial.iter().next()?;
  if !available.contains(first) || !available.contains(first + 1) {
    return None;
  }
  let group = prior.iter().rev().find(|s| s.bindings.contains(first))?;
  let results = if group.nil_declaration() {
    group.bindings
  } else {
    group.statement()?.call_initializer()?
  };
  if results.iter().next() != Some(first) || group.bindings != results || results.count() < 2 {
    return None;
  }
  if results & !initial == Registers::EMPTY
    && matches!(statement, Stmt::Set(_, values) if matches!(values.as_slice(), [Expr::Nil]))
  {
    return Some(first);
  }
  let mut base = first;
  for step in following {
    let s = step.statement()?;
    if base > first {
      // A bare return on 5.4+ records the exact number of active locals.
      // Consecutive initializers ending inside the old group replace it.
      if matches!(s, Stmt::Return{site:Some(site), values}
         if values.is_empty() && site.base==base && site.reserved.contains(base-1))
        && results.contains(base)
      {
        return Some(first);
      }
      let initial = match s {
        Stmt::While(setup, _, body, _) if setup.is_empty() => match body.first()? {
          Stmt::Locals(_, inner, _) => inner.first()?,
          stmt => stmt,
        },
        _ => s,
      };
      if matches!(initial, Stmt::If(test, yes, no) if test.temporary_base().or_else(|| crate::simplify::direct_guard_frame(test, yes, no)) == Some(base))
        && results.contains(base)
      {
        return Some(first);
      }
      if let Some(next) = initial.call_initializer() {
        if next.iter().next() != Some(base) {
          return None;
        }
        return results.contains(base).then_some(first);
      }
    }
    let slots = s.local_initializer()?;
    if slots != range(base, base + slots.count()) {
      return None;
    }
    base += slots.count();
    if !available.contains(base) {
      break;
    }
  }
  None
}

fn scope_start(body: &[Step<'_>], released: Registers) -> Option<usize> {
  let start = body
    .iter()
    .position(|step| step.bindings & released != Registers::EMPTY)?;
  if body[start].bindings & !released != Registers::EMPTY
    && (!body[start].nil_declaration()
      || !body[start + 1..].iter().any(|step| {
        step
          .statement()
          .is_some_and(|stmt| stmt.free_registers() & released != Registers::EMPTY)
      }))
  {
    return None;
  }
  let conflicts = body[start..].iter().enumerate().any(|(index, step)| {
    index != 0 && step.bindings & !released != Registers::EMPTY
      // Closing a captured outer local also introduces a fresh binding.
      // That binding must remain visible after this scope.
      || matches!(step.statement(), Some(Stmt::Close { slots, .. }) if *slots & !released != Registers::EMPTY)
      || step.statement().is_some_and(|stmt| {
        // A new binding may reuse a slot that a later closure captures.
        // Only captures made during this binding's lifetime keep it live.
        crate::simplify::captures(std::slice::from_ref(stmt)) & released != Registers::EMPTY
      })
  });
  (!conflicts).then_some(start)
}

#[test]
fn a_shortened_scope_cannot_hide_a_rebound_outer_local() {
  let body = [
    Stmt::assign(vec![Expr::Reg(1)], vec![Expr::Bool(true)]),
    Stmt::Close {
      slots: slot(0),
      pc: 1,
      base: 0,
      live_after: slot(0),
      kind: crate::ir::CloseKind::Scope(slot(0)),
    },
  ];
  let steps = prototype_steps(&body, Registers::EMPTY, slot(0), |_, needed| {
    DeclarationPlan::new(needed)
  });
  assert_eq!(scope_start(&steps[..1], slot(1)), Some(0));
  assert_eq!(scope_start(&steps, slot(1)), None);
}

#[test]
fn a_loop_initializer_cannot_bind_a_read_after_the_loop() {
  let pair = || {
    Stmt::assign(
      vec![Expr::Reg(4), Expr::Reg(5)],
      vec![Expr::Call(Box::new(Expr::Global(0)), vec![], 4)],
    )
  };
  let loop_stmt = Stmt::For(
    3,
    vec![Expr::K(1), Expr::K(2), Expr::K(1)],
    vec![pair()],
    Box::new(crate::ir::IterationCaptures {
      body_start: 0,
      base: 0,
      label: None,
      shared_close: crate::registers::Registers::EMPTY,
      lexical: Registers::EMPTY,
      carried: Registers::EMPTY,
      reusable: Registers::EMPTY,
      live_at_exit: Registers::EMPTY,
    }),
  );
  let body = [
    loop_stmt,
    pair(),
    Stmt::synthetic_return(vec![Expr::Reg(5)]),
  ];
  let released = slot(4) | slot(5);
  let mut steps = prototype_steps(&body, Registers::EMPTY, released, |_, needed| {
    DeclarationPlan::new(needed)
  });
  let plans = plan_rebindings(&steps, released).unwrap();
  let Stmt::For(_, _, inner, _) = &body[0] else {
    unreachable!()
  };
  let [(0, nested), (1, outer)] = &plans[..] else {
    panic!("expected two declarations")
  };
  assert_eq!(nested.slots, Registers::EMPTY);
  assert_eq!(nested.initializers, [std::ptr::from_ref(&inner[0])]);
  assert_eq!(outer.slots, released);
  steps.remove(1);
  assert!(plan_rebindings(&steps, released).is_none());
}
