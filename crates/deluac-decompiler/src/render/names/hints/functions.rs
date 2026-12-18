//! Names for local functions whose entire body has one identifiable operation.
use super::{global_name, key, lower_initial_word, module};
use crate::ir::{Expr, Node, Stmt};
use Expr::*;

pub(super) fn name(child: &Node) -> Option<String> {
  // A call with no return, a tail call and an explicitly adjusted
  // result can all describe the wrapper. Do not change its arity.
  let result = match child.body.as_deref()? {
    [Stmt::Return { values, .. }] => match values.as_slice() {
      [Spread(call) | SingleResult(call)] => call.as_ref(),
      [value] => value,
      _ => return None,
    },
    [Stmt::Call { expression, .. }] => expression,
    _ => return None,
  };
  let action = match result {
    Method(_, name, ..) => name,
    Call(f, args, _) if matches!(f.as_ref(), Global(k) if global_name(child.f, *k) == Some("require")) =>
    {
      let [path] = args.as_slice() else { return None };
      return prefixed("load", module(child, path)?.explicit()?);
    }
    Call(f, ..) => {
      let Field(_, field) = f.as_ref() else {
        return None;
      };
      key(child, field)?
    }
    Field(_, field) => return prefixed("get", key(child, field)?),
    _ => return None,
  };
  (!action.starts_with('_') && action.len() > 1).then(|| lower_initial_word(action))
}

fn prefixed(prefix: &str, field: &str) -> Option<String> {
  let first = field.as_bytes().first()?;
  first.is_ascii_alphabetic().then(|| {
    format!(
      "{prefix}{}{}",
      first.to_ascii_uppercase() as char,
      &field[1..]
    )
  })
}
