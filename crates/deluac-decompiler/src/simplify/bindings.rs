//! Update register assignments using an already-simplified suffix.
use super::binding_layout::{keeps_consumed_binding, keeps_nil_group};
use super::propagation::substitute_callee_alias;
use super::suffix::{Consumer, SuffixEdit};
use super::{
  is_staged_result, store_field_function, substitute, substitute_with_cells, through,
  Simplification,
};
use crate::ir::{Expr, Stmt};
use crate::pass::Transform;
use crate::registers::Registers as Live;
use crate::source::OptimizationLevel;
use Expr::*;

pub(super) enum NilGroupChange {
  Unchanged,
  Trimmed,
  Removed,
}

pub(super) enum ScalarChange {
  Unchanged,
  Discarded,
  Substituted,
}

pub(super) struct BindingWindow<'a> {
  pub prefix: &'a [Stmt],
  pub live: Live,
  pub on_break: Live,
  pub pins: Live,
  pub settings: &'a Simplification<'a>,
}

pub(super) struct TrimNilGroup<'window, 'settings> {
  pub window: &'window BindingWindow<'settings>,
}

impl Transform<(&mut Stmt, SuffixEdit<'_>)> for TrimNilGroup<'_, '_> {
  type Output = NilGroupChange;

  fn apply(&self, (statement, mut suffix): (&mut Stmt, SuffixEdit<'_>)) -> Self::Output {
    let window = self.window;
    let Stmt::Set(targets, values) = statement else {
      return NilGroupChange::Unchanged;
    };
    if !targets.attributes.is_empty() || targets.len() < 2 || !matches!(values.as_slice(), [Nil]) {
      return NilGroupChange::Unchanged;
    }
    let Some(Consumer {
      statement: consumer,
      live_out,
      ..
    }) = suffix.consumer()
    else {
      return NilGroupChange::Unchanged;
    };
    if keeps_nil_group(targets, consumer) {
      return NilGroupChange::Unchanged;
    }
    let across =
      through(consumer, live_out, window.on_break) | window.pins | window.settings.parameters;
    let count = targets.len();
    targets.regroup().retain(|target| match target {
      Reg(register) => {
        across.contains(*register)
          || (window.live.contains(*register)
            && !substitute(consumer, *register, &Nil, window.pins))
      }
      _ => true,
    });
    if targets.is_empty() {
      NilGroupChange::Removed
    } else if targets.len() < count {
      NilGroupChange::Trimmed
    } else {
      NilGroupChange::Unchanged
    }
  }
}

pub(super) struct RewriteScalar<'window, 'settings> {
  pub window: &'window BindingWindow<'settings>,
}

pub(super) struct FoldCalleeAlias<'window, 'settings> {
  pub window: &'window BindingWindow<'settings>,
}

impl Transform<(&Stmt, SuffixEdit<'_>)> for FoldCalleeAlias<'_, '_> {
  type Output = bool;

  fn apply(&self, (statement, mut suffix): (&Stmt, SuffixEdit<'_>)) -> bool {
    let window = self.window;
    if window.settings.optimization != OptimizationLevel::Readable {
      return false;
    }
    let Some((register, value @ (Global(_) | Field(..)))) = scalar_binding(statement) else {
      return false;
    };
    if (window.pins | window.settings.parameters | window.settings.cells).contains(register) {
      return false;
    }
    let Some(Consumer {
      statement,
      live_out,
      ..
    }) = suffix.consumer()
    else {
      return false;
    };
    !through(statement, live_out, window.on_break).contains(register)
      && substitute_callee_alias(
        statement,
        register,
        value,
        window.pins,
        window.settings.cells,
      )
  }
}

fn scalar_binding(statement: &Stmt) -> Option<(usize, &Expr)> {
  let Stmt::Set(targets, values) = statement else {
    return None;
  };
  if !targets.attributes.is_empty() {
    return None;
  }
  match (targets.as_slice(), values.as_slice()) {
    ([Reg(register)], [value]) => Some((*register, value)),
    _ => None,
  }
}

// A value passed to a callback or stored in a weak table can disappear
// as soon as its last local is overwritten. An intervening statement
// that leaves the register alone does not change that observation.
fn releases_used_value(prefix: &[Stmt], register: usize) -> bool {
  for stmt in prefix.iter().rev() {
    if stmt.free_registers().contains(register) {
      return super::live_in(stmt, Live::EMPTY, Live::EMPTY).contains(register);
    }
    if super::operand_frame_base(stmt).is_some_and(|base| base <= register) {
      return false;
    }
  }
  false
}

impl Transform<(&Stmt, SuffixEdit<'_>)> for RewriteScalar<'_, '_> {
  type Output = ScalarChange;

  fn apply(&self, (statement, mut suffix): (&Stmt, SuffixEdit<'_>)) -> Self::Output {
    let window = self.window;
    let Some((register, value)) = scalar_binding(statement) else {
      return ScalarChange::Unchanged;
    };
    if (window.pins | window.settings.parameters).contains(register) {
      return ScalarChange::Unchanged;
    }
    if !window.live.contains(register) {
      // Even when its value is overwritten before a read, a write can
      // declare a local or copy one of several results. Both emit real
      // instructions. The legacy vararg table is synthesized at entry.
      let discard = if window.settings.optimization == OptimizationLevel::Roundtrip {
        matches!(value, LegacyArgs)
      } else {
        let disposable =
          value.inert() || matches!(value, Table { fields, .. } if fields.is_empty());
        // Preserve the copy until the parallel assignment can be assembled.
        let staged = matches!(value, Reg(src) if *src > register
          && is_staged_result(window.prefix, *src, false));
        // A write below an existing operand frame replaces an earlier
        // binding. Its last reference may be observed through a weak table.
        let update = matches!(value, Nil)
          || window
            .prefix
            .last()
            .and_then(super::operand_frame_base)
            .is_some_and(|base| base > register);
        disposable && !staged && !update && !releases_used_value(window.prefix, register)
      };
      return if discard {
        ScalarChange::Discarded
      } else {
        ScalarChange::Unchanged
      };
    }
    let Some(Consumer {
      statement: consumer,
      live_out,
      later,
    }) = suffix.consumer()
    else {
      return ScalarChange::Unchanged;
    };
    if through(consumer, live_out, window.on_break).contains(register)
      || !window
        .settings
        .readability
        .allows_inline(consumer, register, value)
      || super::references::keeps_evaluation(
        statement,
        register,
        consumer,
        window.settings.reference_tops,
      )
      || keeps_consumed_binding(
        &register,
        value,
        window.prefix,
        consumer,
        later,
        window.settings,
      )
    {
      return ScalarChange::Unchanged;
    }
    let cells = window.settings.cells;
    if store_field_function(consumer, register, value, cells)
      || substitute_with_cells(consumer, register, value, window.pins, cells)
    {
      consumer.absorb_write(statement);
      ScalarChange::Substituted
    } else {
      ScalarChange::Unchanged
    }
  }
}
