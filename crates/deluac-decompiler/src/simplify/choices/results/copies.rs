//! Follow copies at the end of a block back to the local that holds
//! each result. Only register reads can be repeated or reordered.
use super::{keeps_evaluation, scalar_write, Expr, Live, ReadableChoices, Stmt};
use crate::registers::slot;
use Expr::*;

fn local(value: &Expr) -> Option<usize> {
  match value {
    Reg(r) | RetainedLocal(r) => Some(*r),
    _ => None,
  }
}

// Resolve one whole assignment before visiting the preceding one.
// A swap changes both names at once, so don't visit a replaced operand.
fn substitute(value: &mut Expr, targets: &[Expr], inputs: &[Expr]) {
  if let Some(r) = local(value) {
    let source = targets
      .iter()
      .position(|v| local(v) == Some(r))
      .and_then(|i| local(&inputs[i]));
    if let Some(source) = source {
      *value = RetainedLocal(source);
    }
  } else {
    value.for_each_operand(|v| substitute(v, targets, inputs));
  }
}

impl ReadableChoices<'_> {
  fn returned_copies<'b>(
    &self,
    stmt: &'b Stmt,
    prefix: &[Stmt],
    ret: &Stmt,
  ) -> Option<(&'b [Expr], &'b [Expr])> {
    let (Stmt::Set(to, from), Stmt::Return { values, .. }) = (stmt, ret) else {
      return None;
    };
    if to.declares_globals
      || !to.attributes.is_empty()
      || to.declaration.is_some()
      || from.is_empty()
      || to.len() != from.len()
    {
      return None;
    }
    let used = crate::simplify::reads(values);
    let mut destinations = Live::EMPTY;
    for (target, value) in to.iter().zip(from) {
      let (dst, src) = (local(target)?, local(value)?);
      if self.observable.contains(src)
        || self.observable.contains(dst)
        || self.reserved.contains(dst) && dst >= usize::from(self.function.signature.parameters)
        || destinations.contains(dst)
        || !used.contains(dst)
      {
        return None;
      }
      destinations |= slot(dst);
    }
    if let Some(write) = scalar_write(stmt) {
      if self.grouped(&write, values)
        || keeps_evaluation(
          stmt,
          write.slot,
          ret,
          Live::EMPTY,
          None,
          self.evaluation,
          prefix,
        )
      {
        return None;
      }
    }
    Some((to.as_slice(), from))
  }

  pub(super) fn forward_aliases(&self, body: &mut Vec<Stmt>, ret: &mut Stmt) {
    let Stmt::Return { site, values } = &*ret else {
      return;
    };
    // A lookup can observe a change in the peak register count of
    // the function. A callback between results can also change a local.
    if self.observed_stack_limit().is_some()
      || site
        .as_ref()
        .is_some_and(|s| s.after_observer(self.evaluation.frames))
      || !values.iter().all(Expr::callback_free)
    {
      return;
    }
    let mut changed = false;
    while let Some((stmt, prefix)) = body.split_last() {
      let Some((to, from)) = self.returned_copies(stmt, prefix, ret) else {
        break;
      };
      crate::simplify::operands(ret, |expr| substitute(expr, to, from));
      body.pop();
      changed = true;
    }
    if changed {
      crate::simplify::predicates::simplify(
        ret,
        &self.function.constants,
        Live::EMPTY,
        None,
        !self.observable,
      );
    }
  }
}
