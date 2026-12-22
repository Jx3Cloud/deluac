//! Lift a function and its children, then recover lexical scope and entry locals.

use super::attempt::{FlowRecovery, LabelPlan};
use super::lowering::{FunctionEnd, FunctionOutput};
use super::LayoutRecovery;
use super::{
  closed_slots, global_name, names, AssignmentWindowRecovery, Expr, Lift, LocalScopeEnd, Node, Stmt,
};
use crate::bytecode::{
  fields, Arity, InstructionGraph, NormalizedPrototype, Op, Operation, RegisterValue, Store,
  Values, Varargs,
};
use crate::dialect::EntryNils;
use crate::inspection::{Snapshot, Trace};
use crate::ir::{Capture, ReturnSite};
use crate::pass::{Analyze, Transform};
use crate::registers::{range, slot, Registers};
use crate::simplify::{PropagateInitialNil, RecoverCloseScopes, ScopeTerminalCaptures};
use crate::source::{OptimizationLevel, ReadabilityOptions};
use crate::structure::{AnalyzeLoopRegions, ControlFlowGraph};
use std::collections::{HashMap, HashSet};
use Expr::Reg;

mod environments;
#[cfg(test)]
mod iteration_tests;
mod labels;
mod releases;
mod reservations;

pub(crate) type LiftAlternatives = HashMap<String, LiftOptions>;

#[derive(Clone, Copy, Default)]
pub(crate) struct LiftOptions {
  pub terminal_assignments: bool,
  pub prefer_labels: bool,
  pub structured_only: bool,
  pub capture_scopes: bool,
  pub lexical_goto_closes: bool,
  pub register_lifetimes: bool,
  pub assignment_windows: AssignmentWindowRecovery,
}

/// Attributes belong to a local declaration. A heap cell cannot be
/// declared with an attribute, and a backward goto can leave a closing
/// variable live on the exit of what otherwise looks like a while loop.
/// Keep the original block edges in these cases.
fn attributes_fit(body: &[Stmt], f: &NormalizedPrototype<'_>, cells: Registers) -> bool {
  let fits = |b: &[Stmt]| attributes_fit(b, f, cells);
  body.iter().all(|stmt| match stmt {
    Stmt::Set(targets, _) => targets
      .attributes
      .iter()
      .all(|&(slot, _)| !cells.contains(slot)),
    Stmt::While(setup, test, inner, ..) => {
      for stmt in setup {
        if let Stmt::Set(targets, _) = stmt {
          for &(slot, attribute) in &targets.attributes {
            if attribute == super::LocalAttribute::Close
              && !test
                .last_test()
                .and_then(|pc| crate::bytecode::jump_target(&f.code, pc + 1))
                .and_then(|exit| f.code.get(exit))
                .is_some_and(|&word| matches!(fields(word), (Op::Close, base, ..) if base <= slot))
            {
              return false;
            }
          }
        }
      }
      fits(setup) && fits(inner)
    }
    Stmt::If(_, a, b) => fits(a) && fits(b),
    Stmt::ElseIf(arms, tail) => arms.iter().all(|(_, b)| fits(b)) && fits(tail),
    Stmt::Locals(_, inner, _)
    | Stmt::For(_, _, inner, _)
    | Stmt::Each(_, _, _, inner, _)
    | Stmt::Repeat(inner, ..) => fits(inner),
    _ => true,
  })
}

impl<'a> Node<'a> {
  pub fn lift(f: &'a NormalizedPrototype<'a>, optimization: OptimizationLevel) -> Self {
    Self::lift_observed(f, optimization, &ReadabilityOptions::default(), None, None)
  }

  pub(crate) fn lift_observed(
    f: &'a NormalizedPrototype<'a>,
    optimization: OptimizationLevel,
    readability: &ReadabilityOptions,
    choices: Option<(&LiftAlternatives, &str)>,
    trace: Option<&mut Trace<'a, '_>>,
  ) -> Self {
    let callers = releases::Callers::new(f);
    Self::lift_tree(f, optimization, readability, choices, &callers, trace)
  }

  fn lift_tree(
    f: &'a NormalizedPrototype<'a>,
    optimization: OptimizationLevel,
    readability: &ReadabilityOptions,
    choices: Option<(&LiftAlternatives, &str)>,
    callers: &releases::Callers<'a>,
    mut trace: Option<&mut Trace<'a, '_>>,
  ) -> Self {
    // Consume analysis in preorder. Reconstruct children before their parent
    // so the parent can see captured registers and global references.
    let graph = trace.as_mut().and_then(|t| t.graphs.next());
    let children: Vec<_> = f
      .children
      .iter()
      .enumerate()
      .map(|(index, child)| match choices {
        Some((enabled, path)) => Self::lift_tree(
          child,
          optimization,
          readability,
          Some((enabled, &format!("{path}.{index}"))),
          callers,
          trace.as_deref_mut(),
        ),
        None => Self::lift_tree(
          child,
          optimization,
          readability,
          None,
          callers,
          trace.as_deref_mut(),
        ),
      })
      .collect();
    let options = choices
      .and_then(|(enabled, path)| enabled.get(path))
      .copied()
      .unwrap_or_default();
    let lift = match graph {
      Some(graph) => Lift::with_graph(f, optimization, options, graph),
      None => Lift::with_options(f, optimization, options),
    };
    let (node, lost_release) = Self::lift_function(
      lift,
      children,
      optimization,
      readability,
      callers,
      trace.as_deref_mut(),
    );
    if node.optimization == OptimizationLevel::Roundtrip
      || (!lost_release && node.body.is_some() && node.cells == Registers::EMPTY)
    {
      return node;
    }
    // Retaining the allocation can recover a lexical block around
    // captured locals and avoid mutable cells and closure factories.
    // A displaced reference requires this retry even when the first
    // result was structured. Keep the children's results on either path.
    let (retry, _) = Self::lift_function(
      Lift::with_options(f, OptimizationLevel::Roundtrip, options),
      node.children,
      optimization,
      readability,
      callers,
      trace,
    );
    if !lost_release
      && node.body.is_some()
      && (retry.body.is_none() || retry.cells != Registers::EMPTY)
    {
      // The first result is structured. Only replace it if the retry
      // actually removes the cells. Report the attempt either way.
      Self {
        children: retry.children,
        layout_recovery: Some(LayoutRecovery::Retry),
        ..node
      }
    } else {
      retry
    }
  }

  fn lift_function(
    mut lift: Lift<'a>,
    children: Vec<Self>,
    target: OptimizationLevel,
    readability: &ReadabilityOptions,
    callers: &releases::Callers<'a>,
    mut trace: Option<&mut Trace<'a, '_>>,
  ) -> (Self, bool) {
    let retry = target != lift.optimization;
    let f = lift.f;
    let options = lift.options;
    let mut globals: HashSet<_> = children
      .iter()
      .flat_map(|child| child.globals.iter().copied())
      .collect();
    let mut possible_cells = Registers::EMPTY;
    let mut written_captures = Registers::EMPTY;
    let mut written_upvalues = Registers::EMPTY;
    let mut has_explicit_close = false;
    let mut has_tests = false;
    let mut has_test_copy = false;
    let mut has_closing_local = false;
    let mut has_checked_globals = false;
    let environments = environments::inherited(&children);
    for (_, instruction) in lift.graph.iter() {
      match instruction.operation {
        Operation::Load {
          value: RegisterValue::Global(name),
          ..
        }
        | Operation::Store(Store::Global { name, .. }) => globals.extend(global_name(f, name)),
        Operation::Store(Store::Upvalue { index, .. }) => written_upvalues |= slot(index),
        Operation::Closure {
          prototype,
          bindings,
          ..
        } => {
          // Children are complete when their parent is lifted. Follow
          // each write back through intermediate upvalues to its owner.
          if let Some(child) = children
            .get(prototype)
            .filter(|c| c.written_upvalues != Registers::EMPTY)
          {
            for (i, capture) in bindings.iter().enumerate() {
              if child.written_upvalues.contains(i) {
                match capture {
                  Ok(Capture::Local(r)) => written_captures |= slot(r),
                  Ok(Capture::Up(r)) => written_upvalues |= slot(r),
                  Err(_) => {}
                }
              }
            }
          }
        }
        Operation::CheckGlobal(_, key) => {
          has_checked_globals = true;
          if let Some(index) = key.checked_sub(1) {
            globals.extend(global_name(f, index));
          }
        }
        Operation::Close(base) => {
          has_explicit_close = true;
          possible_cells |= lift.all_captures & !Registers::below(base);
        }
        Operation::Test(_) => has_tests = true,
        Operation::TestSet(_) => has_test_copy = true,
        Operation::ToClose(_) => has_closing_local = true,
        _ => {}
      }
    }
    // These bindings make lexical scope observable even at -O3. A
    // skipped close can expose a previous iteration, TBC runs a finalizer,
    // and a checked global must resolve through the active _ENV.
    let mut release_plan = if target == OptimizationLevel::Readable {
      releases::AnalyzeReleases { has_closing_local }.analyze(&lift)
    } else {
      releases::ReleasePlan::default()
    };
    // A constant guard can leave only unconditional jumps, with no
    // TEST instruction. Its skipped arm still determines the frame.
    if target == OptimizationLevel::Readable
      && (has_tests || has_test_copy || release_plan.choice_frame.is_some())
    {
      release_plan.tests.frame = release_plan.choice_frame;
      lift.retained_tests = Some(std::mem::take(&mut release_plan.tests));
    }
    if release_plan.preserve
      || has_checked_globals
      || !environments.is_empty()
      || has_explicit_close
        && (has_closing_local
          || f.language.goto_keyword
            && lift.all_captures != Registers::EMPTY
            && lift.capture_flow().exposes_frame())
    {
      lift.optimization = OptimizationLevel::Roundtrip;
    }
    let incoming = f.incoming_registers();
    let layout = PrototypeLayout {
      reference_frames: std::mem::take(&mut release_plan.reference_frames),
      method_bases: !release_plan.observed_receivers,
      incoming,
      readability: *readability,
      optimization: lift.optimization,
      terminal_assignments: options.terminal_assignments,
      capture_scopes: options.capture_scopes,
      register_lifetimes: options.register_lifetimes,
    };
    let recovered = recover_function_body(&mut lift, &layout, has_explicit_close, possible_cells);
    let optimization = layout.optimization;
    let (mut body, end, cells) = match recovered {
      Some((body, cells)) => (Some(body.statements), body.end, cells),
      None => (None, FunctionEnd::Implicit, Registers::EMPTY),
    };
    if (has_closing_local || cells != Registers::EMPTY)
      && f.language.closing_variables
      && body
        .as_deref()
        .is_some_and(|b| !attributes_fit(b, f, cells))
    {
      body = None;
    }
    // Record field stores while constructors still consist of individual writes.
    // A read-only capture still denotes the incoming parameter. Writes
    // through even a deeply nested closure invalidate that evidence.
    let infer_roles = target == OptimizationLevel::Readable && f.locals.is_empty();
    let unstable = if infer_roles {
      written_captures | cells
    } else {
      lift.all_captures
    };
    let parameter_names = body
      .as_deref()
      .map(|b| names::parameter_names(f, b, unstable, infer_roles))
      .unwrap_or_default();
    let mut node = Self {
      f,
      optimization,
      retained_strings: std::mem::take(&mut release_plan.strings),
      implicit_call_end: release_plan.implicit_call_end,
      layout_recovery: if retry {
        Some(LayoutRecovery::Retry)
      } else if target != optimization {
        Some(LayoutRecovery::Required)
      } else {
        None
      },
      body,
      children,
      cells,
      captured: lift.all_captures,
      written_captures,
      written_upvalues,
      test_reservations: if has_tests && optimization == OptimizationLevel::Roundtrip {
        super::flow::AnalyzeTestReservations.analyze(&lift)
      } else {
        Default::default()
      },
      has_explicit_close,
      return_scope: match end {
        FunctionEnd::ClosingBlock(base) => Some(base),
        _ => None,
      },
      entry_locals: Registers::EMPTY,
      parameter_names,
      globals,
      has_checked_globals,
      environments,
    };
    let returned_local = node.body.as_deref().map_or(Registers::EMPTY, |body| {
      returned_entry_locals(f, body, optimization)
    });
    let entry_after_prefix = reservations::AnalyzeEntryNilAfterPrefix
      .analyze(&lift)
      .or(release_plan.entry_operand);
    let mut snapshot = |pass, before, body: &[Stmt]| {
      if let Some(t) = trace.as_mut() {
        (t.observe)(Snapshot {
          id: f.id,
          pass,
          before,
          count: body.len(),
          statements: &body,
        });
      }
    };
    if let Some(body) = &mut node.body {
      snapshot("simplify", true, body);
      layout.simplify_body(&lift, body, cells, returned_local, entry_after_prefix);
      if optimization == OptimizationLevel::Roundtrip
        && f.compiler.entry_nils == EntryNils::Implicit
      {
        reservations::separate_nils(
          body,
          Registers::below(incoming) | cells | lift.all_captures | lift.live_at(0),
          target == OptimizationLevel::Readable,
        );
      }
      snapshot("simplify", false, body);
      if f.language.goto_keyword {
        snapshot("expose-labels", true, body);
        let jumps = (target == OptimizationLevel::Readable).then(|| labels::jump_targets(body));
        expose_labels(&lift, body, None, cells, jumps.as_ref());
        snapshot("expose-labels", false, body);
      }
      // Keep the original edges through lexical scope and label recovery.
      // Even layout-preserving functions can now simplify their choices.
      // The implicit return still identifies equal exits at function end.
      if target == OptimizationLevel::Readable {
        snapshot("readable", true, body);
        if !has_closing_local && !has_checked_globals {
          releases::discard_redundant_updates(&lift, body, cells, &release_plan, callers);
        }
        let observable = if optimization == OptimizationLevel::Readable {
          cells | lift.all_captures
        } else {
          // A layout-preserving retry still needs the original writes.
          Registers::ALL
        };
        let reserved = Registers::below(incoming) | cells | lift.all_captures;
        let choices = crate::simplify::ReadableChoices {
          evaluation: lift.evaluation_layout(&layout.reference_frames, layout.method_bases),
          choice_frame: release_plan.choice_frame,
          function: f,
          observable,
          reserved: if optimization == OptimizationLevel::Readable {
            reserved
          } else {
            // A lookup above a Lua 5.1 entry declaration may be
            // the first instruction. Even a write-only slot is
            // occupied while the result of that lookup is tested.
            let implicit = if f.compiler.entry_nils == EntryNils::Implicit {
              lift
                .graph
                .value_destination(0)
                .map_or(Registers::EMPTY, Registers::below)
            } else {
              Registers::EMPTY
            };
            reserved | lift.live_at(0) | implicit
          },
          implicit_nil: if f.compiler.entry_nils == EntryNils::Implicit {
            lift.live_at(0) & !reserved & !observable
          } else {
            Registers::EMPTY
          },
          readability,
        };
        crate::simplify::simplify_choices(body, Some(choices));
        if !has_closing_local && !has_checked_globals {
          crate::simplify::simplify_function_exits(body, optimization);
        }
        snapshot("readable", false, body);
      } else {
        crate::simplify::preserve_tested_literals(body, &f.constants);
      }
    }
    if let Some(body) = &node.body {
      node.entry_locals = node.entry_nil_slots(
        body,
        returned_local,
        &lift,
        entry_after_prefix,
        optimization,
      );
    }
    if let Some(body) = &mut node.body {
      if target == OptimizationLevel::Readable && !has_closing_local && !has_checked_globals {
        releases::fold_register_copies(
          &lift,
          body,
          Registers::below(incoming) | node.entry_locals,
          cells,
        );
      }
      if f.signature.stack > 100 && !fits_wide_frame(f, body, cells, node.entry_locals) {
        node.body = None;
        node.cells = Registers::EMPTY;
        node.entry_locals = Registers::EMPTY;
      } else if matches!(end, FunctionEnd::Implicit) {
        snapshot("trim-return", true, body);
        trim_implicit_return(f, body, target);
        snapshot("trim-return", false, body);
        if optimization == OptimizationLevel::Roundtrip {
          reservations::ReleaseEntryLocals.apply((body, &mut node.entry_locals));
          if node.captured == Registers::EMPTY {
            scope_locals_before_tail_call(f, body, &mut node.entry_locals);
          }
        }
      }
    }
    // Scope recovery can put a speculative label behind a new local.
    // Reuse the children and retry this prototype without explicit labels.
    if !options.structured_only
      && lift.attempt.labels.is_some()
      && node.body.as_mut().is_some_and(|body| {
        !labels::scope_skipped_locals(body, node.entry_locals | cells | Registers::below(incoming))
      })
    {
      let structured = LiftOptions {
        structured_only: true,
        ..options
      };
      return Self::lift_function(
        Lift::with_options(f, optimization, structured),
        node.children,
        target,
        readability,
        callers,
        trace,
      );
    }
    let lost_release = optimization == OptimizationLevel::Readable
      && node
        .body
        .as_deref()
        .is_some_and(|body| release_plan.lost(&lift, body));
    if has_checked_globals {
      node.bind_environments();
    }
    (node, lost_release)
  }

  // Lua 5.1 supplies a local named arg in both compatibility modes.
  // Using ... suppresses the table, but the slot still exists and starts nil.
  pub(crate) fn native_arg_binding(&self) -> bool {
    self.optimization == OptimizationLevel::Roundtrip && self.f.signature.varargs.reserves_arg()
  }

  fn entry_nil_slots(
    &self,
    body: &[Stmt],
    returned_local: Registers,
    lift: &Lift<'_>,
    entry_after_prefix: Option<usize>,
    optimization: OptimizationLevel,
  ) -> Registers {
    if self.f.compiler.entry_nils == EntryNils::Explicit {
      return Registers::EMPTY;
    }
    let closure_base = entry_closure_base(lift);
    let parameters = self.f.signature.parameters as usize;
    let unused_compat_arg = self.native_arg_binding()
      && !self.captured.contains(parameters)
      && body
        .iter()
        .all(|stmt| !stmt.free_registers().contains(parameters));
    let first_write = lift
      .attempt
      .entry_assignment_base
      .or(entry_after_prefix)
      .or_else(|| self.f.initial_write_base(0))
      .or(closure_base)
      .or_else(|| {
        if unused_compat_arg && self.f.signature.varargs.creates_arg() {
          lift.graph.value_destination(0)
        } else {
          None
        }
      });
    let entry = first_write.or_else(|| {
      if optimization == OptimizationLevel::Roundtrip {
        guarded_entry_write_base(self.f, body)
      } else {
        None
      }
    });
    let Some(mut end) = entry else {
      return Registers::EMPTY;
    };
    if let [Stmt::Return {
      site: Some(ReturnSite { base, .. }),
      values,
    }, ..] = body
    {
      // Lua returns multiple values from the first temporary slot. At
      // entry, leading nil operands need no instruction to clear them.
      // Their registers precede the first write without reserving locals.
      if values.len() > 1 && matches!(values.first(), Some(Expr::Nil)) {
        end = end.min(*base);
      }
    }
    let mut declared = Registers::below(parameters + usize::from(self.native_arg_binding()));
    // A recovered entry scope already declares its part of the nil prefix.
    if let Some(Stmt::Locals(slots, scope, end)) = body.first() {
      if *end == LocalScopeEnd::Shared
        || matches!(scope.first(), Some(Stmt::Set(_, values)) if matches!(values.as_slice(), [Expr::Nil]))
      {
        declared |= *slots;
      }
    }
    let candidates = Registers::below(end) & !declared;
    if self.cells != Registers::EMPTY || candidates == Registers::EMPTY {
      return Registers::EMPTY;
    }
    let mut bare = Registers::EMPTY;
    for stmt in body {
      let needed = stmt.free_registers() & !declared;
      declared |= needed;
      if !self.can_initialize(stmt, needed) {
        bare |= needed;
      }
    }
    // Lua clears entry locals implicitly. A first write above the parameters
    // leaves an allocated prefix even if no later statement reads it.
    let bare = candidates & (bare | returned_local);
    // Lua 5.1 leaves entry nil declarations implicit in vararg functions
    // too, including the main chunk. The compatibility slot is separate.
    let preserve_prefix = optimization == OptimizationLevel::Roundtrip
      && match self.f.signature.varargs {
        Varargs::Fixed => true,
        Varargs::Variadic => {
          self.f.compiler.entry_nils == EntryNils::Implicit || closure_base.is_some()
        }
        _ => unused_compat_arg,
      };
    if bare == candidates || preserve_prefix && (bare != Registers::EMPTY || first_write.is_some())
    {
      candidates
    } else {
      Registers::EMPTY
    }
  }
}

// A jump to a loop's CLOSE must execute any explicit cell updates.
// They make the label nonterminal, so put the preceding declarations
// in a separate block that ends before the label.
fn expose_cell_updates(body: &mut Vec<Stmt>, label: &mut Option<usize>, cells: Registers) {
  let Some(target) = *label else { return };
  if cells == Registers::EMPTY {
    return;
  }
  let Some(closes) = take_cell_updates(body, target, cells) else {
    return;
  };
  let prefix = std::mem::take(body);
  body.push(Stmt::Locals(
    Registers::EMPTY,
    prefix,
    LocalScopeEnd::Explicit,
  ));
  body.push(Stmt::Label(target));
  body.extend(closes);
  *label = None;
}

// Unlike for loops, while and repeat carry their label in the body.
fn expose_loop_updates(body: &mut Vec<Stmt>, cells: Registers) {
  if cells == Registers::EMPTY {
    return;
  }
  if let Some(Stmt::Label(target)) = body.last() {
    let mut label = Some(*target);
    body.pop();
    expose_cell_updates(body, &mut label, cells);
    if let Some(target) = label {
      body.push(Stmt::Label(target));
    }
  }
}

fn take_cell_updates(body: &mut Vec<Stmt>, target: usize, cells: Registers) -> Option<Vec<Stmt>> {
  if let Some(Stmt::Locals(_, nested, LocalScopeEnd::Inferred | LocalScopeEnd::Shared)) =
    body.last_mut()
  {
    return take_cell_updates(nested, target, cells);
  }
  let split = body
    .iter()
    .rposition(|step| !matches!(step, Stmt::Close { pc, .. } if *pc >= target))
    .map_or(0, |i| i + 1);
  let updates = body[split..]
    .iter()
    .any(|step| matches!(step, Stmt::Close { slots, .. } if *slots & cells != Registers::EMPTY));
  updates.then(|| body.split_off(split))
}

// Inferred local scopes can absorb a trailing label. A branch from
// before those declarations must still be able to reach the label.
fn expose_labels(
  lift: &Lift<'_>,
  body: &mut Vec<Stmt>,
  repeat_test: Option<usize>,
  cells: Registers,
  jumps: Option<&HashSet<usize>>,
) {
  if let Some(targets) = jumps {
    body.retain(|stmt| !matches!(stmt, Stmt::Label(pc) if !targets.contains(pc)));
  }
  // A repeat's trailing bindings can include the until test. Leave its
  // label inside those bindings so the condition reads the same locals.
  let in_test = matches!(body.last(), Some(Stmt::Locals(slots, _, end))
    if repeat_test.is_some_and(|base| super::bindings_reach_repeat_test(*slots, end, base)));
  let len = body.len();
  for (index, stmt) in body.iter_mut().enumerate() {
    match stmt {
      Stmt::Locals(_, b, _) if in_test && index + 1 == len => {
        expose_labels(lift, b, repeat_test, cells, jumps)
      }
      Stmt::Locals(_, b, _) => expose_labels(lift, b, None, cells, jumps),
      Stmt::For(_, _, b, scope) | Stmt::Each(_, _, _, b, scope) => {
        expose_labels(lift, b, None, cells, jumps);
        expose_cell_updates(b, &mut scope.label, cells);
      }
      Stmt::Repeat(b, _, _, base) => {
        expose_labels(lift, b, *base, cells, jumps);
        if base.is_none() {
          expose_loop_updates(b, cells);
        }
      }
      Stmt::While(setup, _, b, _) => {
        expose_labels(lift, setup, None, cells, jumps);
        expose_labels(lift, b, None, cells, jumps);
        expose_loop_updates(b, cells);
      }
      Stmt::If(_, a, b) => {
        expose_labels(lift, a, None, cells, jumps);
        expose_labels(lift, b, None, cells, jumps);
      }
      Stmt::ElseIf(arms, tail) => {
        for (_, b) in arms {
          expose_labels(lift, b, None, cells, jumps);
        }
        expose_labels(lift, tail, None, cells, jumps);
      }
      _ => {}
    }
  }
  // A block before another statement can also have absorbed the
  // label. Move it immediately after its inferred declarations.
  for index in (0..len).rev() {
    if in_test && index + 1 == len {
      continue;
    }
    let (prefix, after) = body.split_at_mut(index);
    if let Stmt::Locals(slots, inner, _) = &mut after[0] {
      if let Some(Stmt::Label(target)) = inner.last() {
        // A terminal label at CLOSE is still inside the block whose
        // slots it releases. An earlier jump from outside those
        // declarations needs the label in the enclosing scope. The
        // loop then places any explicit cell updates after the label.
        if matches!(lift.ins(*target), Some((Op::Close, base, ..)) if slots.contains(base))
          && !Stmt::any_in(
            prefix,
            |stmt| matches!(stmt, Stmt::Goto {label,..} if label == target),
          )
        {
          continue;
        }
        let label = inner.pop().unwrap();
        body.insert(index + 1, label);
      }
    }
  }
}

fn entry_closure_base(lift: &Lift<'_>) -> Option<usize> {
  // A closure allocated above the incoming parameters can follow
  // nil declarations that the compiler leaves to the VM at entry.
  match lift.ins(0) {
    Some((Op::Closure, base, ..)) if lift.optimization == OptimizationLevel::Roundtrip => {
      // A closure assigned to an earlier local may capture a higher
      // one. All slots through that capture have already been declared,
      // including a possible gap between the destination and capture.
      // A later closure in the initial run may be the first to use it.
      let mut end = base;
      let mut pc = 0;
      while let Ok(ins) = lift.graph.lift(pc) {
        let Operation::Closure { target, .. } = ins.operation else {
          break;
        };
        if let Some(capture) = lift
          .graph
          .captures_in(pc..pc + 1)
          .iter()
          .last()
          .filter(|&r| r > target)
        {
          end = end.max(capture + 1);
        }
        pc = ins.end;
      }
      Some(end)
    }
    _ => None,
  }
}

// In a function without captures, a standalone jump out of a loop
// can still belong to an enclosing loop. The compiler must allow
// an ordinary goto or have marked the jump with a reserved close.
// Both headers and blocks are visited in instruction order, so a
// single scan finds the farthest enclosing latch for each jump.
fn allow_loop_transfers(lift: &Lift<'_>, blocks: ControlFlowGraph) -> ControlFlowGraph {
  if !lift.f.language.goto_keyword {
    return blocks;
  }
  if lift.all_captures != Registers::EMPTY {
    return blocks.with_loop_transfers(|_| true);
  }
  let mut headers = lift.loop_headers().iter().peekable();
  let mut end = 0;
  blocks.with_loop_transfers(|pc| {
    if !lift.f.compiler.gotos.can_omit_close()
      && lift.f.code[pc].origin != crate::bytecode::WordOrigin::ReservedClose
    {
      return false;
    }
    let Some(target) = lift.plain_jump_target(pc) else {
      return false;
    };
    if target <= pc {
      return lift
        .loop_headers()
        .get(&target)
        .is_some_and(|&last| last > pc);
    }
    while let Some((_, &last)) = headers.next_if(|&(&head, _)| head <= pc) {
      end = end.max(last);
    }
    target <= end
  })
}

fn recover_function_body(
  lift: &mut Lift<'_>,
  layout: &PrototypeLayout,
  has_explicit_close: bool,
  possible_cells: Registers,
) -> Option<(FunctionOutput, Registers)> {
  let f = lift.f;
  if f.incoming_registers() > usize::from(f.signature.stack) || f.signature.parameters > 200 {
    return None;
  }
  // Large data initializers can contain thousands of words and few branches.
  if f.code.len() > 12000
    && lift
      .graph
      .iter()
      .filter(|(pc, _)| {
        lift.graph.lift(*pc).is_ok_and(|instruction| {
          matches!(
            instruction.operation,
            Operation::Jump
              | Operation::Test(_)
              | Operation::TestSet(_)
              | Operation::ForStep(_)
              | Operation::ForPrepare(_)
              | Operation::IteratorStep { .. },
          )
        })
      })
      .take(12001)
      .count()
      > 12000
  {
    return None;
  }
  if let Some(blocks) = ControlFlowGraph::for_regions(&lift.graph) {
    let blocks = allow_loop_transfers(lift, blocks);
    lift.loop_regions = AnalyzeLoopRegions.analyze(&blocks);
    lift.blocks = Some(blocks);
  }
  // A lexical block preserves the VM's operand evaluation order. A
  // generated cell can introduce an earlier table read. Only then do
  // we need to repeat lowering with those substitutions disabled.
  let recover = |lift: &mut Lift<'_>, cells| {
    let mut body = lower_body(lift, cells)?;
    let cells = layout.prepare_captures(lift, &mut body.statements, has_explicit_close);
    Some((body, cells))
  };
  let native = recover(lift, Registers::EMPTY);
  if possible_cells != Registers::EMPTY
    && native
      .as_ref()
      .is_none_or(|(_, cells)| *cells != Registers::EMPTY)
  {
    return recover(lift, possible_cells);
  }
  native
}

fn lower_body(lift: &mut Lift<'_>, possible_cells: Registers) -> Option<FunctionOutput> {
  let f = lift.f;
  let direct = lift.lower_function(possible_cells, FlowRecovery::Direct, None);
  let needs_sharing = direct.is_none();
  // Sharing a tail can repeat work. Bound that pass.
  let budget = 256 + 8 * f.code.len();
  let shared = FlowRecovery::ShareTails(budget);
  let structured = direct.or_else(|| lift.lower_function(possible_cells, shared, None));
  if lift.attempt.graph_budget == Some(0) {
    return structured;
  }
  if lift.optimization == OptimizationLevel::Readable {
    return structured.or_else(|| {
      if lift.loop_headers().is_empty() {
        return None;
      }
      lift.lower_function(possible_cells, FlowRecovery::ThreadedLoops(budget), None)
    });
  }
  if !f.language.goto_keyword || lift.options.structured_only {
    return structured;
  }
  let candidates = labels::candidates(
    lift,
    structured.as_ref().map(|b| b.statements.as_slice()),
    needs_sharing,
    lift.options.prefer_labels,
  );
  if candidates.is_empty() && !needs_sharing {
    return structured;
  }
  let saved = std::mem::take(&mut lift.attempt);
  let labeled = |lift: &mut Lift<'_>, recovery, plan| {
    lift
      .lower_function(possible_cells, recovery, Some(plan))
      .filter(|body| labels::resolved(&body.statements))
  };
  for targets in candidates {
    let plan = LabelPlan::new(targets);
    // An iterator can identify a transfer to the enclosing while
    // header. Give that loop a chance to supply its own label first.
    if needs_sharing && !lift.options.prefer_labels {
      if let Some(nested) = labels::keep_loops(lift, &plan) {
        if let Some(body) = labeled(lift, FlowRecovery::Direct, nested) {
          return Some(body);
        }
      }
    }
    if let Some(body) = labeled(lift, FlowRecovery::Direct, plan) {
      return Some(body);
    }
  }
  if needs_sharing {
    let simple = lift.attempt.labels.take().unwrap_or_default();
    let (expanded, preserve_order) = labels::standalone_transfers(lift, &simple);
    // A shared tail can erase an intervening block. Prefer the original
    // instruction order when the transfers give evidence of such a block.
    // Otherwise keep loop recovery ahead of explicit back edges.
    if !preserve_order {
      if structured.is_some() {
        lift.attempt = saved;
        return structured;
      }
      if let Some(body) = labeled(lift, shared, LabelPlan::new(simple.targets.clone())) {
        return Some(body);
      }
    }
    if let Some(nested) = labels::keep_loops(lift, &expanded) {
      if let Some(body) = labeled(lift, FlowRecovery::Direct, nested) {
        return Some(body);
      }
    }
    if let Some(body) = labeled(lift, FlowRecovery::Direct, expanded) {
      return Some(body);
    }
    let expanded = lift.attempt.labels.take()?;
    if let Some(body) = labeled(lift, shared, expanded) {
      return Some(body);
    }
    if preserve_order && structured.is_none() {
      return labeled(lift, shared, simple);
    }
  }
  lift.attempt = saved;
  structured
}

struct PrototypeLayout {
  reference_frames: Vec<crate::ir::ReferenceFrame>,
  method_bases: Registers,
  readability: ReadabilityOptions,
  incoming: usize,
  optimization: OptimizationLevel,
  terminal_assignments: bool,
  capture_scopes: bool,
  register_lifetimes: bool,
}

impl PrototypeLayout {
  fn prepare_captures(
    &self,
    lift: &Lift<'_>,
    body: &mut Vec<Stmt>,
    has_explicit_close: bool,
  ) -> Registers {
    let f = lift.f;
    if f.signature.varargs.creates_arg() && self.optimization != OptimizationLevel::Roundtrip {
      body.insert(
        0,
        Stmt::assign(
          vec![Reg(usize::from(f.signature.parameters))],
          vec![Expr::LegacyArgs],
        ),
      );
    }
    if lift.all_captures != Registers::EMPTY && has_explicit_close {
      let parameters = Registers::below(self.incoming);
      // Trim nested close scopes only after locating their local declarations.
      if let Some(base) = nested_close_base(lift) {
        ScopeTerminalCaptures {
          incoming: parameters,
          function: f,
          optimization: self.optimization,
          revisit_nested: false,
          closing_base: Some(base),
        }
        .apply(body.as_mut_slice());
      }
      RecoverCloseScopes {
        incoming: parameters,
        implicit: if f.compiler.entry_nils == EntryNils::Implicit {
          range(
            self.incoming,
            f.initial_write_base(0)
              .or_else(|| entry_closure_base(lift))
              .or_else(|| {
                f.signature
                  .varargs
                  .creates_arg()
                  .then(|| lift.graph.value_destination(0))
                  .flatten()
              })
              .unwrap_or(self.incoming),
          )
        } else {
          Registers::EMPTY
        },
        constants: f.constant_pool(),
        optimization: self.optimization,
        try_capture_scopes: self.capture_scopes,
      }
      .apply(body);
    }
    let (shadows, mut cells) = body
      .iter()
      .fold((0, Registers::EMPTY), |(shadows, cells), stmt| match stmt {
        Stmt::Close { slots, .. } => (shadows + slots.count(), cells),
        _ => (shadows, cells | closed_slots(stmt)),
      });
    // Keep room beneath Lua's local limit for hidden controls and the prelude.
    if shadows + usize::from(f.signature.stack) > 145 {
      cells |= body
        .iter()
        .fold(Registers::EMPTY, |cells, stmt| cells | closed_slots(stmt));
    }
    cells
  }

  fn simplify_body(
    &self,
    lift: &Lift<'_>,
    body: &mut Vec<Stmt>,
    cells: Registers,
    returned_local: Registers,
    entry_after_prefix: Option<usize>,
  ) {
    let f = lift.f;
    let Self {
      incoming,
      optimization,
      ..
    } = *self;
    if let Some(length) = entry_method_setup(f, incoming).filter(|&length| {
      lift.all_captures.contains(incoming + 1)
        && matches!(body.get(length - 3..length), Some([
          Stmt::Set(saved, _), Stmt::Set(lookup, field), Stmt::Set(to, from)
        ]) if matches!((saved.as_slice(), lookup.as_slice(), field.as_slice(), to.as_slice(), from.as_slice()),
            ([Reg(receiver)], [Reg(callee)], [Expr::Field(object, _)], [Reg(result)], [Expr::Call(method, args, _)])
            if *receiver == incoming + 1 && *callee == incoming && *result == incoming
              && matches!(object.as_ref(), Reg(r) if r == receiver)
              && matches!(method.as_ref(), Reg(r) if r == callee)
              && matches!(args.as_slice(), [Reg(r)] if r == receiver)))
    }) {
      // Fold the receiver copy before scoping branches that reuse its slot.
      let mut setup = body.drain(..length).collect();
      crate::simplify::block(
        &mut setup,
        f,
        cells,
        Registers::below(incoming),
        optimization,
        Default::default(),
      );
      body.splice(..0, setup);
    }
    // Close trimming can already have put a capture inside a lexical
    // scope. A sibling arm is free to reuse that register.
    let unscoped_captures = crate::simplify::captures(body);
    let mut branch_captures = ScopeTerminalCaptures {
      incoming: Registers::below(incoming),
      function: f,
      optimization,
      revisit_nested: false,
      closing_base: None,
    }
    .apply(body.as_mut_slice());
    let count = unused_entry_locals(f, body, incoming, optimization);
    let initial = body.drain(..count).collect::<Vec<_>>();
    crate::simplify::block(
      body,
      f,
      cells,
      Registers::below(f.signature.parameters as usize) | returned_local,
      optimization,
      crate::simplify::BlockOptions {
        evaluation: lift.evaluation_layout(&self.reference_frames, self.method_bases),
        terminal_assignments: self.terminal_assignments,
        register_lifetimes: self.register_lifetimes,
        readability: self.readability,
      },
    );
    body.splice(..0, initial);
    crate::simplify::restore_retained_initializers(body);
    // At entry Lua clears every non-argument stack slot. A captured slot
    // can be changed indirectly. The legacy vararg table and recovered
    // entry bindings keep their own names.
    let mut entry = lift
      .attempt
      .entry_assignment_base
      .or(entry_after_prefix)
      .map_or(Registers::EMPTY, |end| range(incoming, end));
    // A single RETURN can read an entry local directly after a loop.
    // Replacing that operand with nil would allocate a fresh result.
    if optimization == OptimizationLevel::Roundtrip {
      if let Some(first) = f.initial_write_base(0).filter(|&first| first > incoming) {
        for stmt in body.iter() {
          if let Stmt::Return { values, .. } = stmt {
            if let [Reg(r)] = values.as_slice() {
              entry |= slot(*r) & Registers::below(first);
            }
          }
        }
      }
    }
    PropagateInitialNil {
      fresh: range(incoming, f.signature.stack as usize) & !(lift.all_captures | entry),
    }
    .apply(body);
    if optimization == OptimizationLevel::Roundtrip
      && unscoped_captures & !branch_captures != Registers::EMPTY
    {
      // Folding the arm's operands can expose its original local
      // initializers for a capture that could not be placed earlier.
      branch_captures |= ScopeTerminalCaptures {
        incoming: Registers::below(incoming),
        function: f,
        optimization,
        revisit_nested: true,
        closing_base: None,
      }
      .apply(body.as_mut_slice());
    }
    let incoming_slots = Registers::below(incoming) | cells | returned_local;
    let outer = incoming_slots | (unscoped_captures & !branch_captures);
    let reserved = reservations::AnalyzeNilReservations {
      lift,
      reference_frames: &self.reference_frames,
      incoming,
      entry_after_prefix,
    }
    .analyze(body.as_slice());
    reservations::RecoverDeclarations {
      lift,
      outer,
      incoming: incoming_slots,
    }
    .apply((body, reserved));
  }
}

pub(super) fn nested_close_base(lift: &Lift<'_>) -> Option<usize> {
  let start = lift.f.code.len().checked_sub(3)?;
  let operation = |pc| {
    lift
      .graph
      .lift(pc)
      .ok()
      .map(|instruction| instruction.operation)
  };
  match (operation(start), operation(start + 1), operation(start + 2)) {
    (
      Some(Operation::Close(nested)),
      Some(Operation::Close(enclosing)),
      Some(Operation::Return(Values {
        count: Arity::Fixed(0),
        ..
      })),
    ) if nested > enclosing => Some(enclosing),
    _ => None,
  }
}

fn scope_locals_before_tail_call(
  f: &NormalizedPrototype<'_>,
  body: &mut Vec<Stmt>,
  entry: &mut Registers,
) {
  let incoming = Registers::below(usize::from(f.signature.parameters));
  let Some((
    Stmt::Return {
      site: Some(ReturnSite { base, .. }),
      values,
    },
    preceding,
  )) = body.split_last()
  else {
    return;
  };
  let [Expr::Spread(call)] = values.as_slice() else {
    return;
  };
  // A tail call starts above the active locals. An implicit nil
  // prefix below its callee remains in scope even when the higher
  // bindings have already been released.
  let active = Registers::below(*base);
  if f.signature.varargs.is_variadic()
    || *base < usize::from(f.signature.parameters)
    || active & !(incoming | *entry) != Registers::EMPTY
    || !matches!(call.as_ref(), Expr::Call(..) | Expr::Method(..))
    || call.reads() & !active != Registers::EMPTY
  {
    return;
  }
  let released = *entry & !active;
  let mut declared = incoming | *entry;
  let declarations: Vec<_> = preceding
    .iter()
    .enumerate()
    .filter_map(|(index, stmt)| {
      let locals = stmt.free_registers() & !declared;
      declared |= locals;
      (locals != Registers::EMPTY).then_some((index, locals))
    })
    .collect();
  if declarations.is_empty() && released == Registers::EMPTY {
    return;
  }
  let mut prefix: Vec<_> = body.drain(..body.len() - 1).collect();
  for (index, locals) in declarations.into_iter().rev() {
    let suffix = prefix.split_off(index);
    prefix.push(Stmt::locals(locals, suffix));
  }
  reservations::preserve_entry_assignment(&mut prefix, released);
  *entry &= active;
  body.insert(0, Stmt::locals(released, prefix));
}

// A first guard can compare parameters before either arm writes an existing
// local. The two arms' first temporaries show how many slots were reserved.
fn guarded_entry_write_base(f: &NormalizedPrototype<'_>, body: &[Stmt]) -> Option<usize> {
  let [Stmt::If(_, yes, no), ..] = body else {
    return None;
  };
  let ([Stmt::Set(yes, _)], [Stmt::Set(no, _)]) = (yes.as_slice(), no.as_slice()) else {
    return None;
  };
  let ([Reg(dest)], [Reg(other)]) = (yes.as_slice(), no.as_slice()) else {
    return None;
  };
  let parameters = f.signature.parameters as usize;
  if f.signature.varargs.is_variadic() || dest != other || *dest < parameters {
    return None;
  }
  let [test, jump, ..] = &f.code[..] else {
    return None;
  };
  let parameter_or_constant = |operand| operand < parameters || operand >= 256;
  match fields(*test) {
    (Op::Eq | Op::Lt | Op::Le, _, left, right, _)
      if parameter_or_constant(left) && parameter_or_constant(right) => {}
    (Op::Test, input, ..) if input < parameters => {}
    _ => return None,
  }
  let (Op::Jmp, _, _, _, offset) = fields(*jump) else {
    return None;
  };
  let target = 2usize.checked_add_signed(crate::bytecode::jump_distance(offset))?;
  let first = f.initial_write_base(2)?;
  (target > 2 && *dest < first && f.initial_write_base(target) == Some(first)).then_some(first)
}

pub(super) fn entry_local_slots(
  f: &NormalizedPrototype<'_>,
  optimization: OptimizationLevel,
) -> Registers {
  if optimization != OptimizationLevel::Roundtrip
    || f.signature.varargs.is_variadic()
    || f.compiler.entry_nils == EntryNils::Explicit
  {
    return Registers::EMPTY;
  }
  let params = usize::from(f.signature.parameters);
  range(params, f.initial_write_base(0).unwrap_or(params))
}

// Return operands marked by the lifter can refer to locals initialized at
// entry even when the assignments and returns occur inside loops or branches.
fn returned_entry_locals(
  f: &NormalizedPrototype<'_>,
  body: &[Stmt],
  optimization: OptimizationLevel,
) -> Registers {
  fn returned(body: &[Stmt], candidates: Registers) -> Registers {
    if candidates == Registers::EMPTY {
      return Registers::EMPTY;
    }
    body.iter().fold(Registers::EMPTY, |locals, stmt| {
      locals
        | match stmt {
          Stmt::Return { values, .. } => match values.as_slice() {
            [Expr::RetainedLocal(reg)] => candidates & slot(*reg),
            _ => Registers::EMPTY,
          },
          Stmt::If(_, yes, no) => returned(yes, candidates) | returned(no, candidates),
          Stmt::ElseIf(arms, tail) => arms
            .iter()
            .fold(returned(tail, candidates), |locals, (_, arm)| {
              locals | returned(arm, candidates)
            }),
          Stmt::Locals(slots, inner, ..) => returned(inner, candidates & !*slots),
          Stmt::For(_, _, inner, _)
          | Stmt::Each(_, _, _, inner, _)
          | Stmt::Repeat(inner, _, ..) => returned(inner, candidates),
          Stmt::While(setup, _, inner, ..) => {
            returned(setup, candidates) | returned(inner, candidates)
          }
          _ => Registers::EMPTY,
        }
    })
  }
  returned(body, entry_local_slots(f, optimization))
}

fn trim_implicit_return(
  f: &NormalizedPrototype<'_>,
  body: &mut Vec<Stmt>,
  optimization: OptimizationLevel,
) {
  let Some((Stmt::Return { values, .. }, preceding)) = body.split_last() else {
    return;
  };
  if !values.is_empty() {
    return;
  }
  fn ends_with_return(body: &[Stmt]) -> bool {
    match body.last() {
      Some(Stmt::Return { .. }) => true,
      Some(Stmt::If(_, yes, no)) => ends_with_return(yes) && ends_with_return(no),
      Some(Stmt::ElseIf(arms, tail)) => {
        ends_with_return(tail) && arms.iter().all(|(_, arm)| ends_with_return(arm))
      }
      Some(Stmt::Locals(_, scoped, ..)) => ends_with_return(scoped),
      _ => false,
    }
  }
  let is_bare_return = |word| {
    let (op, _, results, _, _) = fields(word);
    op == Op::Return && results == 1
  };
  // Lua appends an implicit return even after an explicit bare return.
  let explicit = optimization == OptimizationLevel::Roundtrip
    && matches!(&f.code[..], [.., a, b] if is_bare_return(*a) && is_bare_return(*b))
    && {
      let implicit = f.code.len() - 1;
      let graph = InstructionGraph::for_code(&f.code);
      // An unreachable branch exit can still target the implicit return.
      // Otherwise the preceding bare return can be the explicit join.
      graph.stays_in_prefix(implicit)
        && (!ends_with_return(preceding)
          || !graph.iter().any(|(_, instruction)| {
            instruction
              .flow
              .successors
              .into_iter()
              .flatten()
              .any(|(next, _)| next == implicit)
          }))
    };
  if !explicit {
    body.pop();
  }
}

pub(super) fn entry_method_setup(f: &NormalizedPrototype<'_>, incoming: usize) -> Option<usize> {
  if f.signature.varargs.creates_arg() {
    return None;
  }
  let (op, dest, ..) = fields(*f.code.first()?);
  let loads_receiver =
    matches!(op, Op::GetUpval | Op::GetGlobal | Op::GetTable) && dest == incoming;
  let start = usize::from(loads_receiver);
  let [method, call] = f.code.get(start..start + 2)? else {
    return None;
  };
  let (Op::Method, base, receiver, ..) = fields(*method) else {
    return None;
  };
  let (Op::Call, called, 2, 2, _) = fields(*call) else {
    return None;
  };
  let receiver_ready = if loads_receiver {
    receiver == base
  } else {
    receiver < base
  };
  (base == incoming && called == base && receiver_ready).then_some(start + 3)
}

// Consecutive entry assignments can reserve low local slots even when the
// initial values are never read.
fn unused_entry_locals(
  f: &NormalizedPrototype<'_>,
  body: &[Stmt],
  incoming: usize,
  optimization: OptimizationLevel,
) -> usize {
  let parameters = f.signature.parameters as usize;
  let roundtrip = optimization == OptimizationLevel::Roundtrip;
  let mut preserve = 0;
  for (pc, (stmt, word)) in body.iter().zip(f.code.iter()).enumerate() {
    let register = incoming + pc;
    let (op, dest, b, c, _) = fields(*word);
    let inert = (op == Op::Move && b < register)
      || op == Op::LoadK
      || (op == Op::LoadBool && c == 0)
      || (roundtrip && op == Op::NewTable && b == 0 && c == 0);
    // A direct constant store into a parameter allocates no temporaries.
    // The preceding parameter copy still has its own slot.
    let direct_store_after_copy = roundtrip
      && op == Op::Move
      && b < parameters
      && f.code.get(pc + 1).is_some_and(|word| {
        matches!(fields(*word), (Op::SetTable, table, key, value, _)
          if table < parameters && key >= 256 && value >= 256)
      });
    let before_closure_or_return = roundtrip
      && inert
      && f.code.get(pc + 1).is_some_and(|word| match fields(*word) {
        (Op::Closure, base, ..) => base > register,
        (Op::Return, _, 1, _, _) => true,
        _ => false,
      });
    // Constant field writes need no temporary. A following allocation above
    // the initializer shows that the intervening writes kept its slot live.
    let mut after_stores = pc + 1;
    if roundtrip && inert {
      while let Some(&word) = f.code.get(after_stores) {
        match fields(word) {
          (Op::SetTable, table, key, value, _)
            if table < register && key >= 256 && value >= 256 => {}
          (Op::SetGlobal | Op::SetUpval, value, ..) if value == register => {}
          _ => break,
        }
        after_stores += 1;
      }
    }
    let stores_keep_slot = after_stores > pc + 1
      && f
        .initial_write_base(after_stores)
        .is_some_and(|next| next > register);
    // Testing an earlier local uses its existing register. A new operand
    // above this initializer on the fallthrough still needs the slot.
    let guard_keeps_slot = roundtrip
      && matches!(op, Op::LoadK | Op::LoadBool)
      && matches!(f.code.get(pc + 1..pc + 3), Some([test, jump])
        if matches!(fields(*test), (Op::Test, tested, ..) if tested < register)
          && matches!(fields(*jump), (Op::Jmp, _, _, _, offset) if crate::bytecode::jump_distance(offset) > 0))
      && f.initial_write_base(pc + 3) == Some(register + 1);
    if dest != register
      || !(inert || matches!(op, Op::GetGlobal | Op::GetTable))
      || stmt.local_initializer() != Some(slot(register))
      || !(direct_store_after_copy
        || before_closure_or_return
        || stores_keep_slot
        || guard_keeps_slot
        || f
          .initial_write_base(pc + 1)
          .is_some_and(|next| next > register))
    {
      break;
    }
    let rest = &body[pc + 1..];
    let used = rest
      .iter()
      .any(|stmt| stmt.free_registers().contains(register));
    if used
      && !stores_keep_slot
      && (!roundtrip
        || !inert
        || crate::simplify::before(rest, Registers::EMPTY, Registers::EMPTY).contains(register))
    {
      break;
    }
    if inert {
      preserve = pc + 1;
    }
  }
  preserve
}

// The VM can reuse stack slots that become distinct locals or temporary
// argument lists in source. Check wide frames after eliminating temporaries.
fn fits_wide_frame(
  f: &NormalizedPrototype<'_>,
  body: &[Stmt],
  cells: Registers,
  entry_locals: Registers,
) -> bool {
  fn scoped_locals(body: &[Stmt], cells: Registers) -> usize {
    let mut shadows = 0;
    let mut peak = 0;
    for stmt in body {
      let nested = match stmt {
        Stmt::Close { slots, .. } => {
          shadows += (*slots & !cells).count();
          0
        }
        Stmt::Locals(slots, b, ..) => slots.count() + scoped_locals(b, cells & !*slots),
        Stmt::For(_, _, b, _) => 4 + scoped_locals(b, cells),
        Stmt::Each(_, n, _, b, _) => 3 + n + scoped_locals(b, cells),
        Stmt::If(_, a, b) | Stmt::While(a, _, b, ..) => {
          scoped_locals(a, cells).max(scoped_locals(b, cells))
        }
        Stmt::ElseIf(arms, tail) => arms.iter().fold(scoped_locals(tail, cells), |n, (_, b)| {
          n.max(scoped_locals(b, cells))
        }),
        Stmt::Repeat(b, _, ..) => scoped_locals(b, cells),
        _ => 0,
      };
      peak = peak.max(shadows + nested);
    }
    peak
  }
  // The renderer declares a register at its first statement. Earlier
  // nested blocks are already closed when later declarations enter
  // scope, so measure the peak at each statement, not across the body.
  let params = Registers::below(f.argument_slots());
  let mut declared = params | cells | entry_locals;
  let mut peak = declared.count();
  let mut shadows = 0;
  for stmt in body {
    declared |= stmt.free_registers();
    peak = peak.max(declared.count() + shadows + scoped_locals(std::slice::from_ref(stmt), cells));
    if let Stmt::Close { slots, .. } = stmt {
      shadows += (*slots & !cells).count();
    }
  }
  // A captured parameter can have both an incoming name and a cell.
  // The list helper may be needed on every release. Only Lua 5.1
  // also needs helpers for getfenv and the legacy argument table.
  let prelude = if f.language.implicit_arg { 3 } else { 1 };
  let locals = peak + (params & cells).count() + prelude;
  let span = f
    .code
    .iter()
    .map(|w| {
      let (op, base, b, c, _) = fields(*w);
      // Fixed results can initialize the local registers directly.
      // Only those outside the declaration frame need extra slots.
      let results = |count: usize| {
        let n = count.saturating_sub(1);
        n - (declared & range(base, (base + n).min(256))).count()
      };
      match op {
        Op::Call => b.max(results(c)),
        Op::Vararg => results(b),
        Op::TailCall | Op::Return => b,
        Op::SetList => b + 3, // the list helper also receives the table and offset
        _ => 0,
      }
    })
    .max()
    .unwrap_or(0);
  locals <= 200 && locals + span < 250
}
