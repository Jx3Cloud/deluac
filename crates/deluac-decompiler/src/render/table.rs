//! Lay out constructors from structured fields. Keys and values stay in evaluation order.
use super::{Expr, Node, Render, Scope};
use crate::func::{Constant, Layout};
use crate::source::{GenerateOptions, TableCellAlign, TableStyle};
use crate::Result;

struct Field {
  key: Option<String>,
  value: String,
  numeric: bool,
  string: bool,
}

impl Render<'_> {
  pub(super) fn table(
    &mut self,
    entries: &[(Option<Expr>, Expr)],
    node: &Node,
    scope: &Scope,
    id: &str,
    level: usize,
    offset: usize,
  ) -> Result<String> {
    if entries.is_empty() {
      return Ok("{}".into());
    }
    let style = self.options.generate;
    let drop_keys = style.table_drop_index_keys && consecutive_scalars(entries, node, self.layout);
    let mut fields = Vec::with_capacity(entries.len());
    for (index, value) in entries {
      let field = match index {
        Some(k) if !drop_keys => Some(match self.field_name(node, k, level + 1) {
          Some(name) => name.into_owned(),
          None => format!("[{}]", self.expr(k, node, scope, id, level + 1)?),
        }),
        _ => None,
      };
      let constant = match value {
        Expr::K(k) => node.f.constants.get(*k),
        _ => None,
      };
      let column = field.as_ref().map_or(0, |name| name.chars().count() + 3);
      let mut text = self.expr_at(value, node, scope, id, level + 1, column)?;
      if field.is_none() && matches!(value, Expr::Call(..) | Expr::Method(..) | Expr::Varargs) {
        text = format!("({text})")
      }
      fields.push(Field {
        key: field,
        value: text,
        numeric: constant.is_some_and(Constant::is_number),
        string: constant.is_some_and(|k| k.as_string().is_some()),
      });
    }
    let available = self.layout_at(node, level, offset).remaining();
    Ok(constructor(fields, &style, level, available))
  }
}

// Only a complete sequence of explicit positive keys with scalar, non-nil
// values can become list fields. In particular, never change call arity.
fn consecutive_scalars(fields: &[(Option<Expr>, Expr)], n: &Node, layout: Layout) -> bool {
  fields.iter().enumerate().all(|(i, (key, value))| {
    let Some(Expr::K(k)) = key else { return false };
    let Some(key) = n.f.constants.get(*k).filter(|k| k.is_number()) else {
      return false;
    };
    let number = crate::listing::literal(key, layout);
    number
      .strip_suffix(".0")
      .unwrap_or(&number)
      .parse::<usize>()
      == Ok(i + 1)
      && match value {
        Expr::Bool(_) => true,
        Expr::K(k) => n
          .f
          .constants
          .get(*k)
          .is_some_and(|v| !matches!(v, Constant::Nil)),
        _ => false,
      }
  })
}

fn constructor(
  fields: Vec<Field>,
  style: &GenerateOptions,
  level: usize,
  available: Option<usize>,
) -> String {
  let outer = " ".repeat(level * style.indent_width);
  let inner = " ".repeat((level + 1) * style.indent_width);
  let aligned = style.table_style == TableStyle::Aligned;
  let width = style
    .table_align_width
    .unwrap_or(style.max_line_length.unwrap_or(85))
    .min(style.max_line_length.unwrap_or(usize::MAX));
  let mut items: Vec<_> = fields
    .iter()
    .map(|f| match &f.key {
      Some(k) => format!("{k} = {}", f.value),
      None => f.value.clone(),
    })
    .collect();
  let simple = !items.iter().any(|s| s.contains('\n'));
  let len = items.iter().map(String::len).sum::<usize>() + 2 * items.len();
  if simple
    && match style.table_style {
      TableStyle::Compact => true,
      TableStyle::Balanced => {
        (style.max_line_length.is_some() || len < 85)
          && available.is_none_or(|remaining| len + 2 <= remaining)
      }
      TableStyle::Aligned => {
        len + 2 + outer.len() <= width
          && (style.table_align_width.is_some() && style.max_line_length.is_none()
            || available.is_none_or(|remaining| len + 2 <= remaining))
      }
      TableStyle::Expanded => false,
    }
  {
    return format!("{{ {} }}", items.join(", "));
  }
  if aligned && style.table_align_eq {
    align_records(&fields, &mut items, style.table_align_eq_max_spaces);
  }
  let rows = if aligned
    && simple
    && fields.iter().all(|f| {
      f.key.is_none() && (!f.string || f.value.chars().count() <= style.table_align_string_width)
    }) {
    grid(
      &fields,
      width.saturating_sub(inner.len()),
      style.table_align_cells,
    )
  } else {
    items
  };
  format!(
    "{{\n{inner}{}\n{outer}}}",
    rows.join(&format!(",\n{inner}"))
  )
}

// Bound alignment to runs of similar-width record keys, so a single long
// name cannot force every other field far to the right.
fn align_records(fields: &[Field], items: &mut [String], limit: usize) {
  let mut start = 0;
  while start < fields.len() {
    let Some(key) = &fields[start].key else {
      start += 1;
      continue;
    };
    let (mut min, mut max) = (key.chars().count(), key.chars().count());
    let mut end = start + 1;
    while let Some(Some(k)) = fields.get(end).map(|f| f.key.as_ref()) {
      let width = k.chars().count();
      if max.max(width) - min.min(width) > limit {
        break;
      }
      min = min.min(width);
      max = max.max(width);
      end += 1;
    }
    for i in start..end {
      let key = fields[i].key.as_deref().unwrap();
      items[i] = format!("{key:max$} = {}", fields[i].value);
    }
    start = end;
  }
}

fn grid(fields: &[Field], width: usize, align: TableCellAlign) -> Vec<String> {
  let cell = fields
    .iter()
    .map(|f| f.value.chars().count())
    .max()
    .unwrap_or(0);
  let columns = (width.saturating_add(1) / (cell + 2)).max(1);
  fields
    .chunks(columns)
    .map(|row| {
      let mut line = String::new();
      for (i, field) in row.iter().enumerate() {
        if i > 0 {
          line.push_str(", ");
        }
        let value = &field.value;
        if align == TableCellAlign::Right || align == TableCellAlign::Auto && field.numeric {
          line.push_str(&format!("{value:>cell$}"));
        } else if i + 1 < row.len() {
          line.push_str(&format!("{value:<cell$}"));
        } else {
          line.push_str(value);
        }
      }
      line
    })
    .collect()
}
