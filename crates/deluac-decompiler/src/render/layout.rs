//! Break expressions at syntax boundaries, before encoding the Lua source.
//! A child can already occupy several lines. Only its first and last lines
//! share space with the enclosing expression.

use super::{Node, Render};

pub(super) const READABLE_WIDTH: usize = 100;

#[derive(Clone, Copy)]
pub(super) struct Line {
  level: usize,
  offset: usize,
  step: usize,
  limit: Option<usize>,
}

impl Render<'_> {
  pub(super) fn layout_at(&self, n: &Node, level: usize, offset: usize) -> Line {
    let style = &self.options.generate;
    // Preserve the definition line of a single-line closure by default.
    let one_line =
      style.use_definition_lines && n.f.first_line != 0 && n.f.first_line == n.f.last_line;
    Line {
      level,
      offset,
      step: style.indent_width,
      limit: style
        .max_line_length
        .or_else(|| (n.readable_syntax() && !one_line).then_some(READABLE_WIDTH)),
    }
  }
}

fn first(text: &str) -> usize {
  text
    .split_once('\n')
    .map_or(text, |(head, _)| head)
    .chars()
    .count()
}

fn last(start: usize, text: &str) -> usize {
  match text.rsplit_once('\n') {
    Some((_, tail)) => tail.chars().count(),
    None => start + text.chars().count(),
  }
}

impl Line {
  fn start(self) -> usize {
    self.level * self.step + self.offset
  }

  pub(super) fn remaining(self) -> Option<usize> {
    self.limit.map(|limit| limit.saturating_sub(self.start()))
  }

  pub(super) fn reserve(mut self, suffix: &str) -> Self {
    self.limit = self.limit.map(|limit| limit.saturating_sub(suffix.len()));
    self
  }

  fn indent(self, level: usize) -> String {
    " ".repeat(level * self.step)
  }

  pub(super) fn infix(self, left: &str, op: &str, right: &str) -> String {
    if self
      .limit
      .is_some_and(|limit| last(self.start(), left) + op.len() + 2 + first(right) > limit)
    {
      format!("{left}\n{}{op} {right}", self.indent(self.level + 1))
    } else {
      format!("{left} {op} {right}")
    }
  }

  fn fits(self, mut column: usize, parts: &[String], closing: usize) -> bool {
    let Some(limit) = self.limit else { return true };
    for (index, part) in parts.iter().enumerate() {
      if index > 0 {
        column += 2;
      }
      if column + first(part) > limit {
        return false;
      }
      column = last(column, part);
    }
    column + closing <= limit
  }

  // Keep a table or closure together with its body when an enclosing
  // call moves it onto a continuation line. Lua literals use escaped
  // newlines, so these line breaks belong to the renderer.
  fn push_indented(self, text: &mut String, part: &str) {
    if part.contains('\n') && self.step > 0 {
      text.push_str(&part.replace('\n', &format!("\n{}", self.indent(1))));
    } else {
      text.push_str(part);
    }
  }

  // Use the fewest rows that fit. For equally short layouts minimize
  // the sum of squared widths so a final argument need not sit alone.
  // Lists are bounded by Lua's register frame. Only wrapped lists need
  // this search, which stops at the first overflow on each row.
  fn continued(self, parts: &[String], inline: bool) -> String {
    let indent = self.indent(self.level + 1);
    let limit = self.limit.unwrap_or(usize::MAX);
    let widths = parts
      .iter()
      .map(|s| (!s.contains('\n')).then(|| s.chars().count()))
      .collect::<Vec<_>>();
    let end = parts.len();
    let mut best = vec![(usize::MAX, usize::MAX, end); end + 1];
    best[end] = (0, 0, end);
    for i in (0..end).rev() {
      let mut column = if inline && i == 0 {
        self.start()
      } else {
        indent.len()
      };
      for (j, width) in widths.iter().enumerate().skip(i) {
        column += width.unwrap_or(0) + if j == i { 0 } else { 2 };
        let used = column + usize::from(j + 1 < end);
        if j > i && (width.is_none() || used > limit) {
          break;
        }
        let (lines, cost, _) = best[j + 1];
        let cost = cost.saturating_add(used.saturating_mul(used));
        best[i] = best[i].min((lines + 1, cost, j + 1));
        if width.is_none() {
          break;
        }
      }
    }
    let mut result = String::new();
    let mut start = 0;
    while start < end {
      let finish = best[start].2;
      if start != 0 {
        result.push(',');
      }
      let leading = start == 0 && inline;
      if leading {
        result.push(' ');
      } else {
        result.push('\n');
        result.push_str(&indent);
      }
      for (index, part) in parts[start..finish].iter().enumerate() {
        if index > 0 {
          result.push_str(", ");
        }
        if leading {
          result.push_str(part);
        } else {
          self.push_indented(&mut result, part);
        }
      }
      start = finish;
    }
    result
  }

  pub(super) fn call(self, func: &str, parts: &[String]) -> String {
    if self.limit.is_none()
      || parts.is_empty()
      || self.fits(last(self.start(), func) + 1, parts, 1)
      || parts.len() == 1
        && !parts[0].contains('\n')
        && self
          .limit
          .is_some_and(|limit| first(&parts[0]) + (self.level + 1) * self.step > limit)
    {
      return format!("{func}({})", parts.join(", "));
    }
    format!(
      "{func}({}\n{})",
      self.continued(parts, false),
      self.indent(self.level)
    )
  }

  pub(super) fn list(self, prefix: &str, parts: &[String]) -> String {
    if let [value] = parts {
      if !value.contains('\n')
        && self.limit.is_some_and(|limit| {
          let width = first(value);
          self.start() + width > limit && (self.level + 1) * self.step + width <= limit
        })
      {
        return format!("{prefix}\n{}{value}", self.indent(self.level + 1));
      }
      return format!("{prefix} {value}");
    }
    if parts.len() < 2 || self.fits(self.start(), parts, 0) {
      return format!("{prefix} {}", parts.join(", "));
    }
    let head = &parts[0];
    if self
      .limit
      .is_some_and(|limit| self.start() + first(head) + 1 > limit)
    {
      return format!("{prefix}{}", self.continued(parts, false));
    }
    format!("{prefix}{}", self.continued(parts, true))
  }
}
