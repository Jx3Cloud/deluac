//! Join only complete concatenations of literal byte strings.

use super::{key, lua_literal, Constant, Expr, Node, Render};
use std::borrow::Cow;

impl Render<'_> {
  pub(super) fn field_name<'a>(
    &self,
    node: &'a Node,
    expr: &Expr,
    level: usize,
  ) -> Option<Cow<'a, str>> {
    if let Some(name) = key(node, expr) {
      return Some(Cow::Borrowed(name));
    }
    let bytes = joined_bytes(
      node,
      expr,
      self
        .layout_at(node, level, 0)
        .remaining()
        .unwrap_or(super::layout::READABLE_WIDTH),
    )?;
    node
      .f
      .language
      .field_identifier(&bytes)
      .map(|name| Cow::Owned(name.to_owned()))
  }

  pub(super) fn joined_string(
    &self,
    expr: &Expr,
    node: &Node,
    level: usize,
    offset: usize,
  ) -> Option<String> {
    let limit = self
      .layout_at(node, level, offset)
      .remaining()
      .unwrap_or(super::layout::READABLE_WIDTH);
    // UTF-8 needs at most four bytes per character. Check the final width
    // again after quoting, including any escapes or display hints.
    let bytes = joined_bytes(node, expr, limit.saturating_mul(4))?;
    let text = lua_literal(&Constant::String(bytes), self.layout, &self.options);
    (text.chars().count() <= limit).then_some(text)
  }
}

fn joined_bytes(node: &Node, expr: &Expr, limit: usize) -> Option<Vec<u8>> {
  if node.optimization != super::OptimizationLevel::Readable
    || !matches!(expr, Expr::Binary("..", ..))
  {
    return None;
  }
  let mut bytes = Vec::new();
  append(expr, node, &mut bytes, limit)?;
  bytes.push(0);
  Some(bytes)
}

// Walk the expression tree in its original grouping. In `"a" .. "b" .. x`
// the rightmost concatenation can call __concat with "b" as its argument.
// Only an explicitly grouped left operand could become "ab" in this case.
fn append(expr: &Expr, node: &Node, bytes: &mut Vec<u8>, limit: usize) -> Option<()> {
  match expr {
    Expr::Binary("..", left, right, _) => {
      append(left, node, bytes, limit)?;
      append(right, node, bytes, limit)
    }
    Expr::K(i) => {
      if node.retained_strings.binary_search(i).is_ok() {
        return None;
      }
      let part = node.f.constants.get(*i)?.as_string()?.strip_suffix(&[0])?;
      // An escaped NUL belongs to the string. Strip only the terminator
      // from each constant, then quote the combined bytes exactly once.
      if part.len() > limit.saturating_sub(bytes.len()) {
        return None;
      }
      bytes.extend_from_slice(part);
      Some(())
    }
    _ => None,
  }
}
