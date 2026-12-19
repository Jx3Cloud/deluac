//! Names for local functions whose entire body has one identifiable operation.
use super::{constant_text, global_name, key, lower_initial_word, module, prefixed, Constant};
use crate::ir::{Expr, Node, Stmt};
use Expr::*;

pub(super) fn name(child: &Node) -> Option<String> {
  // A call with no return, a tail call and an explicitly adjusted
  // result can all describe the wrapper. Do not change its arity.
  let body = match child.body.as_deref()? {
    [body @ .., Stmt::Return { values, .. }] if values.is_empty() => body,
    body => body,
  };
  let result = match body {
    [] => return Some("noop".into()),
    [Stmt::Set(targets, values)] => return setter(child, targets, values),
    [Stmt::Return { values, .. }] => match values.as_slice() {
      [Spread(call) | SingleResult(call)] => call.as_ref(),
      [value] => value,
      _ => return None,
    },
    [Stmt::Call { expression, .. }] => expression,
    _ => return None,
  };
  let fixed = |n| child.f.signature.parameters == n && !child.f.signature.varargs.is_variadic();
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
    Up(_) if fixed(0) => return Some("getValue".into()),
    Reg(0) | RetainedLocal(0) if fixed(1) => return Some("identity".into()),
    Binary(op @ ("==" | "~="), a, b, _) if fixed(1) => {
      return predicate(child, op, a, b).or_else(|| predicate(child, op, b, a));
    }
    _ => return None,
  };
  (!action.starts_with('_') && action.len() > 1).then(|| lower_initial_word(action))
}

// A function that sets a field must take the stored value directly.
// A constant reset or a calculation is a different operation.
fn setter(child: &Node, targets: &[Expr], values: &[Expr]) -> Option<String> {
  if child.f.signature.varargs.is_variadic() {
    return None;
  }
  let [Reg(input) | RetainedLocal(input)] = values else {
    return None;
  };
  match (child.f.signature.parameters, *input, targets) {
    (1, 0, [Up(_)]) => Some("setValue".into()),
    (1, 0, [Field(owner, field)]) if matches!(**owner, Up(_) | TableUpvalue(_) | Global(_)) => {
      prefixed("set", key(child, field)?)
    }
    (2, 1, [Field(owner, field)]) if matches!(**owner, Reg(0) | RetainedLocal(0)) => {
      prefixed("set", key(child, field)?)
    }
    _ => None,
  }
}

fn predicate(child: &Node, op: &str, value: &Expr, constant: &Expr) -> Option<String> {
  let literal = match constant {
    K(k) => child.f.constants.get(*k)?,
    Nil => &Constant::Nil,
    Bool(true) => &Constant::Bool(true),
    Bool(false) => &Constant::Bool(false),
    _ => return None,
  };
  match (op, value, literal) {
    ("~=", Field(owner, field), Constant::Nil) if matches!(**owner, Reg(0) | RetainedLocal(0)) => {
      prefixed("has", key(child, field)?)
    }
    ("==", Reg(0) | RetainedLocal(0), Constant::Bool(true)) => Some("isTrue".into()),
    ("==", Reg(0) | RetainedLocal(0), Constant::Bool(false)) => Some("isFalse".into()),
    ("==", Reg(0) | RetainedLocal(0), Constant::Nil) => Some("isNil".into()),
    ("==", Call(f, args, _), c)
      if matches!(f.as_ref(), Global(k) if global_name(child.f, *k) == Some("type"))
        && matches!(args.as_slice(), [Reg(0) | RetainedLocal(0)]) =>
    {
      let kind = constant_text(c.as_string()?)?;
      match kind {
        "nil" | "boolean" | "number" | "string" | "table" | "function" | "thread" | "userdata" => {
          prefixed("is", kind)
        }
        _ => None,
      }
    }
    _ => None,
  }
}
