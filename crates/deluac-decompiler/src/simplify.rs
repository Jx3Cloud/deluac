//! Run expression, assignment, constructor, and scope passes over structured IR.
mod allocation;
mod assignments;
mod binding_layout;
mod bindings;
mod capture_setup;
mod captures;
mod children;
mod choices;
mod constructors;
mod expressions;
mod frame_scopes;
mod initializers;
mod iterator_setup;
mod liveness;
mod predicates;
mod propagation;
mod readability;
mod references;
mod rewrite;
mod scopes;
mod suffix;
mod windows;

pub(super) use allocation::{
  branch_frame, branch_local_frame, direct_guard_frame, guarded_return_base, local_limit,
  loop_local_limit, operand_frame_base,
};
pub(super) use assignments::{
  assignment_constants_in_order, parallel_assignment, retained_staged_stores,
  simplify_assignment_padding,
};
use assignments::{is_staged_result, store_field_function};
use capture_setup::{capture_setup_start, fold_captured_calls, retain_surplus_initializers};
pub(super) use capture_setup::{CapturedCallOperands, PlanCapturedCallOperands};
pub(super) use captures::captures;
use captures::{expression_captures, new_captures, operand_captures};
use children::simplify_children;
pub(super) use choices::{
  assigned_initializer, simplify_choices, simplify_function_exits, unused_effects, PlanChoiceArm,
  ReadableChoices,
};
pub(super) use constructors::constructor_frame;
pub(super) use expressions::simplify_expr;
pub(super) use frame_scopes::{RecoverCapturedFrameScopes, RecoverLiteralFrameScopes};
pub(super) use initializers::{
  captures_reusing_branch_slots, count_scoped_nil, scope_initializers, ReleaseGuardTemporaries,
  ScopeReservations,
};
pub(super) use liveness::before;
use liveness::{closure_destination, live_in, reads, through};
pub(super) use predicates::fixed_truth;
pub(super) use predicates::literal_jumps::preserve_tested_literals;
use propagation::{operands, substitute};
pub(super) use propagation::{substitute_operand, substitute_with_cells};
pub(super) use scopes::{restore_retained_initializers, RecoverCloseScopes, ScopeTerminalCaptures};

use crate::func::Constant;
use crate::ir::{Expr, Stmt};
use crate::pass::{Analyze, Transform};
use crate::registers::{slot as bit, Registers as Live};
use crate::source::{OptimizationLevel, ReadabilityOptions};
use Expr::*;

/// A leading SETUPVAL or RETURN can read a fresh slot without any preceding
/// LOADNIL. Propagate its initial value until a statement could change it.
pub(super) struct PropagateInitialNil {
  pub fresh: Live,
}

impl Transform<&mut [Stmt]> for PropagateInitialNil {
  type Output = ();

  fn apply(&self, body: &mut [Stmt]) {
    let mut fresh = self.fresh;
    for stmt in body {
      if fresh == Live::EMPTY {
        break;
      }
      if let Stmt::Set(_, values) | Stmt::Return { values, .. } = stmt {
        for v in values {
          if matches!(v, Reg(r) if fresh.contains(*r)) {
            *v = Nil;
          }
        }
      }
      match stmt {
        Stmt::Set(to, _) => {
          for dst in to.iter() {
            if let Reg(r) | RetainedLocal(r) = dst {
              fresh &= !bit(*r);
            }
          }
        }
        // At a branch or loop, either path might have assigned the slot.
        _ => fresh &= !stmt.free_registers(),
      }
    }
  }
}

struct Simplification<'a> {
  evaluation: crate::ir::EvaluationLayout<'a>,
  // Only a full block has comparisons. Standalone operand and
  // constructor folds do not need the compiler's comparison policy.
  dual_rk: bool,
  entry_nils: crate::dialect::EntryNils,
  // Pool order and size matter for bytecode layout. A value test also
  // needs literals normalized from immediate operands, such as LOADI.
  constants: &'a [Constant],
  literals: &'a [Constant],
  cells: Live,
  parameters: Live,
  loop_outer_slots: Live,
  iterator_values: Live,
  branch_inputs: Live,
  try_terminal_assignments: bool,
  try_capture_scopes: bool,
  try_register_lifetimes: bool,
  readability: ReadabilityOptions,
  optimization: OptimizationLevel,
}

impl<'a> Simplification<'a> {
  fn new(
    constants: &'a [Constant],
    cells: Live,
    parameters: Live,
    optimization: OptimizationLevel,
  ) -> Self {
    Self {
      evaluation: Default::default(),
      dual_rk: false,
      // Without a prototype, keep potentially implicit declarations.
      entry_nils: crate::dialect::EntryNils::Implicit,
      constants,
      literals: constants,
      cells,
      parameters,
      loop_outer_slots: Live::EMPTY,
      iterator_values: Live::EMPTY,
      branch_inputs: Live::EMPTY,
      try_terminal_assignments: false,
      try_capture_scopes: false,
      try_register_lifetimes: false,
      readability: ReadabilityOptions::default(),
      optimization,
    }
  }
}

/// Structural probes use the default policy. Apply user constraints only to
/// real statement lists, never to synthetic returns used during recognition.
#[derive(Default)]
pub(crate) struct BlockOptions<'a> {
  pub evaluation: crate::ir::EvaluationLayout<'a>,
  pub terminal_assignments: bool,
  pub register_lifetimes: bool,
  pub readability: ReadabilityOptions,
}

pub(crate) fn block(
  body: &mut Vec<Stmt>,
  function: &crate::bytecode::NormalizedPrototype<'_>,
  cells: Live,
  parameters: Live,
  optimization: OptimizationLevel,
  options: BlockOptions<'_>,
) {
  let constants = function.constant_pool();
  let settings = Simplification {
    evaluation: options.evaluation,
    dual_rk: function.compiler.dual_rk,
    entry_nils: function.compiler.entry_nils,
    literals: &function.constants,
    try_terminal_assignments: options.terminal_assignments,
    try_register_lifetimes: options.register_lifetimes,
    readability: options.readability,
    ..Simplification::new(constants, cells, parameters, optimization)
  };
  fold_captured_calls(body, Live::EMPTY, Live::EMPTY, &settings);
  if optimization == OptimizationLevel::Roundtrip {
    windows::simplify_returning_arms(body, Live::EMPTY, Live::EMPTY, &settings);
    if let Some(init @ Stmt::Set(targets, _)) = body.first() {
      if matches!(targets.first(), Some(Reg(first)) if parameters == Live::below(*first)) {
        if let Some(locals) = init.local_initializer() {
          retain_surplus_initializers(body, locals, Live::EMPTY, Live::EMPTY);
        }
      }
    }
  }
  let plan = windows::AnalyzeCaptureWindows.analyze((body.as_slice(), &settings));
  let split_long_block = plan.split_long_block;
  windows::SimplifyCaptureWindows.apply((plan, body, &settings));
  if split_long_block {
    // Once the nested values have been simplified, adjacent writes can
    // finish the outer constructor across the original window boundaries.
    let captured = captures(body) | cells;
    let merged = constructors::fold_adjacent_fields(body, cells, constants);
    if captured == Live::EMPTY {
      // Coalescing fields can shrink a long block enough for one window.
      // Let the same rewrites see setup and consumers that were split apart.
      if body.len() <= windows::OPTIMIZATION_WINDOW {
        if optimization == OptimizationLevel::Roundtrip {
          constructors::PreserveConstructorStoreOrder(constants).apply(body);
        }
        rewrite::block(body, Live::EMPTY, Live::EMPTY, captured, &settings);
      }
      constructors::fold_exported_table(body);
    } else if merged && body.len() <= windows::OPTIMIZATION_WINDOW {
      // A later closure can capture the slot after a table has been
      // exported. Rebuild the capture windows for the shorter block.
      let plan = windows::AnalyzeCaptureWindows.analyze((body.as_slice(), &settings));
      windows::SimplifyCaptureWindows.apply((plan, body, &settings));
    }
  }
  scopes::finish_function_closes(body, &settings);
  if optimization == OptimizationLevel::Roundtrip {
    simplify_choices(body, None);
  }
}
fn simplify_capture_scope(
  body: &mut Vec<Stmt>,
  exit: Live,
  on_break: Live,
  pins: Live,
  fresh_captures: Live,
  declared: Live,
  settings: &Simplification<'_>,
) {
  if fresh_captures != Live::EMPTY {
    fold_captured_calls(body, exit, on_break, settings);
    if settings.optimization == OptimizationLevel::Roundtrip && declared != Live::EMPTY {
      retain_surplus_initializers(body, declared, exit, on_break);
    }
    if let Some(first) = body
      .iter()
      .position(|stmt| new_captures(stmt) & fresh_captures != Live::EMPTY)
      .map(|index| capture_setup_start(body, index, pins, settings))
      .filter(|&index| index > 0)
    {
      // Finish initializers while fresh bindings are still private, then
      // rejoin the scope with its open bindings protected.
      let mut tail = body.split_off(first);
      simplify(&mut tail, exit, on_break, pins, settings);
      let required = before(&tail, exit, on_break);
      // Preserve reads of a forward declaration before its later assignment.
      // Other literals can still be operands of a larger initializer.
      let keep = if settings.optimization == OptimizationLevel::Roundtrip
        && matches!(body.first(), Some(init @ Stmt::Set(_, from))
          if init.local_initializer() == Some(declared) && matches!(from.as_slice(), [Nil]))
      {
        declared
      } else {
        Live::EMPTY
      };
      simplify(
        body,
        required,
        on_break,
        (pins & !fresh_captures) | keep,
        settings,
      );
      let suffix = body.len();
      body.append(&mut tail);
      simplify_with_prepared_suffix(body, exit, on_break, pins, settings, suffix);
      return;
    }
  }
  simplify(body, exit, on_break, pins, settings);
}

fn simplify(
  body: &mut Vec<Stmt>,
  exit: Live,
  on_break: Live,
  pins: Live,
  settings: &Simplification<'_>,
) {
  simplify_with_prepared_suffix(body, exit, on_break, pins, settings, body.len());
}

fn simplify_with_prepared_suffix(
  body: &mut Vec<Stmt>,
  exit: Live,
  on_break: Live,
  pins: Live,
  settings: &Simplification<'_>,
  suffix: usize,
) {
  simplify_children(body, exit, on_break, pins, settings, suffix);
  rewrite::block(body, exit, on_break, pins, settings);
  if settings.optimization == OptimizationLevel::Roundtrip && pins != Live::EMPTY {
    // Revisit call operands after constructors and their nested closures
    // have collapsed into single arguments.
    fold_captured_calls(body, exit, on_break, settings);
  }
}
