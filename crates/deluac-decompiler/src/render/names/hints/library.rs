//! Local names suggested by direct calls to the Lua standard library.
//! An unrelated receiver can expose the same field with different semantics.
use crate::dialect::constant_text;
use crate::ir::{global_name, Expr, Node};
use crate::render::key;
use Expr::*;

type Roles = &'static [&'static str];

#[derive(Default)]
pub(super) struct Signature {
  pub inputs: Roles,
  pub results: Roles,
}

fn roles(inputs: Roles, results: Roles) -> Signature {
  Signature { inputs, results }
}

pub(super) fn signature(node: &Node, callee: &Expr, args: &[Expr]) -> Signature {
  let global = |k| global_name(node.f, k);
  let (table, name) = match callee {
    Global(k) => (Some(""), global(*k)),
    Field(owner, k) => {
      let Global(table) = **owner else {
        return Signature::default();
      };
      (global(table), key(node, k))
    }
    _ => return Signature::default(),
  };
  let (Some(table), Some(name)) = (table, name) else {
    return Signature::default();
  };
  match (table, name) {
    ("", "pairs") => roles(&["tbl"], &[]),
    ("", "next" | "rawget") => roles(&["tbl", "key"], &[]),
    ("", "ipairs") => roles(&["items"], &[]),
    ("", "rawset") => roles(&["tbl", "key", "value"], &[]),
    ("", "setmetatable") => roles(&["tbl", "mt"], &[]),
    ("", "getmetatable") => roles(&[], &["mt"]),
    ("", "pcall") => roles(&["fn"], &["ok", "result"]),
    ("", "xpcall") => roles(&["fn", "handler"], &["ok", "result"]),
    ("", "require") => roles(&["module"], &[]),
    ("", "dofile") => roles(&["path"], &[]),
    ("", "loadfile") => roles(&["path"], &["chunk", "err"]),
    ("", "load" | "loadstring") => roles(&[], &["chunk", "err"]),
    ("", "type") => roles(&[], &["kind"]),
    ("", "tostring") => roles(&[], &["text"]),
    ("", "tonumber") => roles(&[], &["number"]),
    ("", "select") if counts_arguments(node, args) => roles(&[], &["count"]),
    ("io", "open") => roles(&["path", "mode"], &["file", "err"]),
    ("io", "lines") => roles(&["path"], &[]),
    ("table", "insert") => match args {
      [.., Spread(_)] => roles(&["items"], &[]),
      [_, _] => roles(&["items", "value"], &[]),
      [_, _, _] => roles(&["items", "index", "value"], &[]),
      _ => Signature::default(),
    },
    ("table", "remove") => roles(&["items", "index"], &[]),
    ("table", "concat") => roles(&["parts", "separator", "start", "finish"], &["joined"]),
    ("table", "sort") => roles(&["items", "compare"], &[]),
    ("" | "table", "unpack") => roles(&["items", "start", "finish"], &[]),
    ("string", "find") => roles(&["text", "pattern", "init", "plain"], &["start", "finish"]),
    ("string", "match") => roles(&["text", "pattern", "init"], &["match"]),
    ("string", "gmatch") => roles(&["text", "pattern"], &["iterator"]),
    ("string", "gsub") => roles(
      &["text", "pattern", "replacement", "limit"],
      &["result", "replacements"],
    ),
    ("string", "sub") => roles(&["text", "start", "finish"], &["substring"]),
    ("string", "byte") => roles(&["text", "start", "finish"], &["byte"]),
    ("string", "char") => roles(&[], &["text"]),
    ("string", "len") => roles(&["text"], &["length"]),
    ("string", "lower") => roles(&["text"], &["lowercase"]),
    ("string", "upper") => roles(&["text"], &["uppercase"]),
    ("string", "reverse") => roles(&["text"], &["reversed"]),
    ("string", "format") => roles(&["format"], &["formatted"]),
    ("coroutine", "create") => roles(&[], &["thread"]),
    ("coroutine", "resume") => roles(&[], &["ok", "result"]),
    ("coroutine", "status") => roles(&[], &["status"]),
    ("package", "searchpath") => roles(&[], &["path", "err"]),
    ("math", "modf") => roles(&[], &["integer", "fraction"]),
    ("math", "frexp") => roles(&[], &["mantissa", "exponent"]),
    _ => Signature::default(),
  }
}

fn counts_arguments(node: &Node, args: &[Expr]) -> bool {
  let Some(K(k)) = args.first() else {
    return false;
  };
  node
    .f
    .constants
    .get(*k)
    .and_then(|c| c.as_string())
    .and_then(constant_text)
    == Some("#")
}
