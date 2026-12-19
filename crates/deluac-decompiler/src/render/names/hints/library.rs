//! Local names suggested by calls to the Lua standard library.
//! An unrelated receiver can expose the same field with different semantics.
use super::Hints;
use crate::dialect::constant_text;
use crate::ir::{Expr, Node};
use Expr::*;

pub(super) const METATABLE: &str = "mt";

type Roles = &'static [&'static str];

#[derive(Default)]
pub(super) struct Signature {
  pub inputs: Roles,
  pub results: Roles,
}

fn roles(inputs: Roles, results: Roles) -> Signature {
  Signature { inputs, results }
}

pub(super) fn signature(hints: &Hints, callee: &Expr, args: &[Expr]) -> Signature {
  let node = hints.node;
  let Some((table, name)) = hints.aliases.symbol(node, callee) else {
    return Signature::default();
  };
  match (table, name) {
    ("", "pairs") => roles(&["tbl"], &[]),
    ("", "next" | "rawget") => roles(&["tbl", "key"], &[]),
    ("", "ipairs") => roles(&["items"], &[]),
    ("", "rawset") => roles(&["tbl", "key", "value"], &[]),
    ("", "setmetatable") => roles(&["tbl", METATABLE], &[]),
    ("", "getmetatable") => roles(&[], &[METATABLE]),
    ("", "pcall") => roles(&["fn"], &["ok", "result"]),
    ("", "xpcall") => roles(&["fn", "handler"], &["ok", "result"]),
    ("", "require") => roles(&["moduleName"], &[]),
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
    ("string", name) => string_signature(node, name, args.split_first()),
    ("utf8", "codes") => roles(&["text"], &[]),
    ("coroutine", "create") => roles(&[], &["thread"]),
    ("coroutine", "resume") => roles(&[], &["ok", "result"]),
    ("coroutine", "status") => roles(&[], &["status"]),
    ("package", "searchpath") => roles(&[], &["path", "err"]),
    ("math", "modf") => roles(&[], &["integer", "fraction"]),
    ("math", "frexp") => roles(&[], &["mantissa", "exponent"]),
    _ => Signature::default(),
  }
}

pub(super) fn method(hints: &Hints, receiver: &Expr, name: &str, args: &[Expr]) -> Signature {
  if !hints.aliases.is_text(hints.node, receiver) {
    return Signature::default();
  }
  string_signature(hints.node, name, Some((receiver, args)))
}

pub(super) fn returns_string(name: &str) -> bool {
  matches!(
    name,
    "format" | "gsub" | "sub" | "upper" | "lower" | "reverse" | "rep"
  )
}

fn string_signature(node: &Node, name: &str, arguments: Option<(&Expr, &[Expr])>) -> Signature {
  match name {
    "find" => roles(&["text", "pattern", "init", "plain"], &["start", "finish"]),
    "match" => roles(&["text", "pattern", "init"], &["match"]),
    "gmatch" => roles(&["text", "pattern"], &["iterator"]),
    "gsub" => roles(
      &["text", "pattern", "replacement", "limit"],
      &["result", "replacements"],
    ),
    "sub" => roles(&["text", "start", "finish"], &["substring"]),
    "byte" => roles(&["text", "start", "finish"], &["byte"]),
    "char" => roles(&[], &["text"]),
    "len" => roles(&["text"], &["length"]),
    "lower" => roles(&["text"], &["lowercase"]),
    "upper" => roles(&["text"], &["uppercase"]),
    "reverse" => roles(&["text"], &["reversed"]),
    "rep" => roles(&["text", "count", "separator"], repetition(node, arguments)),
    "format" => roles(&["format"], &["formatted"]),
    _ => Signature::default(),
  }
}

fn repetition(node: &Node, arguments: Option<(&Expr, &[Expr])>) -> Roles {
  // A final call or vararg can also supply a separator.
  let unit = match arguments {
    Some((text, [count])) if !matches!(count, Spread(_)) => literal(node, text),
    _ => None,
  };
  match unit.filter(|s| !s.is_empty()) {
    Some(s) if s.trim_matches(' ').is_empty() => &["spaces"],
    Some(s) if s.trim_matches('\t').is_empty() => &["tabs"],
    Some(s) if s.trim_matches('\n').is_empty() => &["newlines"],
    _ => &["repeated"],
  }
}

fn counts_arguments(node: &Node, args: &[Expr]) -> bool {
  args.first().and_then(|arg| literal(node, arg)) == Some("#")
}

fn literal<'a>(node: &'a Node, arg: &Expr) -> Option<&'a str> {
  let K(k) = arg else {
    return None;
  };
  node
    .f
    .constants
    .get(*k)
    .and_then(|c| c.as_string())
    .and_then(constant_text)
}
