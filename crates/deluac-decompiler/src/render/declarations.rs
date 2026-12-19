//! Rejoin short local declarations that the lifter split into separate writes.

use super::{names::AnalyzeLocalReads, Render, Scope};
use crate::ir::{Capture, Expr, LocalScopeEnd, Node, Stmt};
use crate::pass::{Analyze, Plan};
use crate::registers::{range, Registers};
use crate::source::OptimizationLevel;
use crate::Result;
use std::borrow::Cow;
use Expr::*;

// One LOADNIL can reset an existing binding and declare its neighbours.
// The declaration already initializes the fresh slots. Only the old ones
// need explicit writes. A cell can have an observable assignment.
fn remaining_clears(n: &Node, stmt: &Stmt, fresh: Registers) -> Option<Registers> {
  if fresh == Registers::EMPTY {
    return None;
  }
  let Stmt::Set(lhs, rhs) = stmt else {
    return None;
  };
  if !lhs.attributes.is_empty() || !matches!(rhs.as_slice(), [Nil]) {
    return None;
  }
  let slots = stmt.local_initializer()?;
  (slots & fresh == fresh && slots & n.cells == Registers::EMPTY).then_some(slots & !fresh)
}

// A function body acquires fresh locals at the first unbound write.
// Inside a branch each nested Locals statement owns its bindings.
#[derive(Clone, Copy)]
pub(super) enum Site {
  Function {
    reads: Registers,
  },
  Scoped {
    slots: Registers,
    continuation_reads: Registers,
  },
  Branch,
}

const MAX_BINDINGS: usize = 4;

struct Initializer<'a> {
  slots: Registers,
  body: &'a [Stmt],
  value: Cow<'a, Expr>,
}

struct Declaration<'a> {
  slots: Registers,
  initializers: Vec<Initializer<'a>>,
  rest: &'a [Stmt],
}

fn simple(value: &Expr) -> bool {
  match value {
    Reg(_) | RetainedLocal(_) | Up(_) | TableUpvalue(_) | Global(_) | K(_) | Bool(_) | Nil
    | Varargs => true,
    Field(base, key) => simple(base) && simple(key),
    Call(f, args, _) | Method(f, _, args, _) => simple(f) && args.iter().all(simple),
    Table { fields, .. } => fields.is_empty(),
    _ => false,
  }
}

struct PlanDeclaration<'a> {
  body: &'a [Stmt],
  site: Site,
}

impl<'a> PlanDeclaration<'a> {
  // Even when a layout retry keeps LOADNIL, a direct scalar overwrite
  // can initialize the new local. Neither statement can invoke Lua,
  // and both forms write the same slot. A call or lookup can depend
  // on the extra slot occupied by the declaration.
  fn first_writes(&self, n: &Node, s: &Scope) -> Option<Declaration<'a>> {
    let bound = match self.site {
      Site::Function { .. } => None,
      Site::Scoped { slots, .. } => Some(slots),
      Site::Branch => return None,
    };
    let body = self.body;
    let (slots, updates) = match body {
      [Stmt::Set(to, initial), updates @ ..]
        if matches!(initial.as_slice(), [Nil])
          && !to.declares_globals
          && to.attributes.is_empty() =>
      {
        (body[0].local_initializer()?, updates)
      }
      // Lua 5.1 can omit the leading nil write at function entry.
      [Stmt::If(_, yes, _), ..] => (yes.first()?.local_initializer()?, body),
      _ => return None,
    };
    if slots.count() > MAX_BINDINGS
      || slots & (s.locals | n.cells) != Registers::EMPTY
      || bound.is_some_and(|active| active != slots)
      || n.local_environments(body) & slots != Registers::EMPTY
      || n
        .environments
        .iter()
        .any(|c| matches!(c, Capture::Local(r) if slots.contains(*r)))
    {
      return None;
    }
    if let [branch @ Stmt::If(test, _, _), rest @ ..] = updates {
      if slots.count() != 1 || test.reads() & !s.locals != Registers::EMPTY {
        return None;
      }
      let dst = slots.iter().next()?;
      let value = crate::simplify::assigned_initializer(branch, dst, &n.f.constants)?;
      if dst >= s.regs.len() || value.reads() & !s.locals != Registers::EMPTY {
        return None;
      }
      return Some(Declaration {
        slots,
        initializers: vec![Initializer {
          slots,
          body,
          value: Cow::Owned(value),
        }],
        rest,
      });
    }
    // Each update can see earlier values. A direct copy from a slot that
    // still contains its initial nil needs no reference to an outer name.
    let Stmt::Set(to, initial) = &body[0] else {
      return None;
    };
    let mut visible = s.locals;
    let mut cleared = slots;
    let mut rest = updates;
    let mut initializers = Vec::new();
    for (target, slot) in to.iter().zip(slots.iter()) {
      let [Stmt::Set(update, values), tail @ ..] = rest else {
        return None;
      };
      let [value] = values.as_slice() else {
        return None;
      };
      let value = match value {
        Reg(r) | RetainedLocal(r) if cleared.contains(*r) => &initial[0],
        _ => value,
      };
      if slot >= s.regs.len()
        || *target != Reg(slot)
        || update.as_slice() != [Reg(slot)]
        || update.declares_globals
        || !update.attributes.is_empty()
        || !value.callback_free()
        // Even a callback-free expression such as `not ...` can stage
        // an operand above the local and release a callee's temporary.
        || n.layout_recovery.is_some() && update.temporary_base(values).is_some()
        || value.reads() & !visible != Registers::EMPTY
      {
        return None;
      }
      let binding = range(slot, slot + 1);
      visible |= binding;
      if !matches!(value, Nil) {
        cleared &= !binding;
      }
      initializers.push(Initializer {
        slots: binding,
        body,
        value: Cow::Borrowed(value),
      });
      rest = tail;
    }
    Some(Declaration {
      slots,
      initializers,
      rest,
    })
  }
}

impl<'a> Plan<(&Node<'_>, &Scope)> for PlanDeclaration<'a> {
  type Output = Option<Declaration<'a>>;

  fn plan(&self, (n, s): (&Node, &Scope)) -> Self::Output {
    let merged = self.first_writes(n, s);
    if merged.is_some() || matches!(self.site, Site::Scoped { .. }) {
      return merged;
    }
    let mut body = self.body;
    let stripped = n.f.locals.is_empty();
    if !stripped && s.declarations.is_none()
      || matches!(self.site, Site::Function { .. })
        && !matches!(body, [Stmt::Set(..), Stmt::Set(..), ..])
    {
      return None;
    }
    let declared = s.locals | n.cells;
    let mut slots = Registers::EMPTY;
    let mut initializers: Vec<Initializer<'_>> = Vec::new();
    let mut next = None;
    // Keep all names and values in easy visual correspondence.
    while slots.count() < MAX_BINDINGS {
      let (bound, block) = if matches!(self.site, Site::Branch) {
        let [Stmt::Locals(bound, inner, LocalScopeEnd::Inferred)] = body else {
          break;
        };
        (Some(*bound), inner.as_slice())
      } else {
        (None, body)
      };
      let [Stmt::Set(to, values), rest @ ..] = block else {
        break;
      };
      let ([Reg(first), ..], [value]) = (to.as_slice(), values.as_slice()) else {
        break;
      };
      let Some(pc) = to.range() else { break };
      let end = *first + to.len();
      let fresh = range(*first, end);
      // Independent of the debug table, each step must introduce fresh
      // consecutive registers and read only previously visible bindings.
      if end > s.regs.len()
        || next.is_some_and(|pair| pair != (*first, pc.start))
        || slots.count() + to.len() > MAX_BINDINGS
        || bound.is_some_and(|b| b != fresh || b & n.captured != Registers::EMPTY)
        || fresh & declared != Registers::EMPTY
        || !to.attributes.is_empty()
        || to.declares_globals
        || to.declaration.is_some()
        || !to.iter().zip(*first..).all(|(e, r)| *e == Reg(r))
        || n
          .environments
          .iter()
          .any(|c| matches!(c, Capture::Local(r) if fresh.contains(*r)))
        || !simple(value)
        || value.reads() & !declared != Registers::EMPTY
      {
        break;
      }
      // With no debug lifetimes, keep only distinct fields of one binding.
      if stripped {
        let Some((owner, key)) = value.binding_field() else {
          break;
        };
        if to.len() != 1
          || initializers.iter().any(|prev| {
            prev
              .value
              .binding_field()
              .is_none_or(|(base, index)| base != owner || key == index)
          })
        {
          break;
        }
      }
      initializers.push(Initializer {
        slots: fresh,
        body: block,
        value: Cow::Borrowed(value),
      });
      body = rest;
      slots |= fresh;
      next = Some((end, pc.end));
      if !stripped && s.declarations.as_ref()?.together(slots, pc.end) {
        return (initializers.len() > 1).then_some(Declaration {
          slots,
          initializers,
          rest,
        });
      }
      // Only the last expression can supply a second result.
      if to.len() != 1 {
        break;
      }
    }
    (stripped && initializers.len() > 1).then_some(Declaration {
      slots,
      initializers,
      rest: body,
    })
  }
}

impl Render<'_> {
  // Lua 5.1 can extend a LOADNIL to higher slots. Clear existing
  // locals first so the declarations join that same instruction.
  pub(super) fn mixed_clear(
    &mut self,
    n: &Node,
    s: &Scope,
    stmt: &Stmt,
    fresh: Registers,
    level: usize,
  ) -> Result<bool> {
    let Some(old) = remaining_clears(n, stmt, fresh) else {
      return Ok(false);
    };
    let Some(first) = fresh.iter().next() else {
      return Ok(false);
    };
    if old & !s.locals != Registers::EMPTY
      || (n.optimization != OptimizationLevel::Readable
        && (old == Registers::EMPTY || old & !Registers::below(first) != Registers::EMPTY))
    {
      return Ok(false);
    }
    for slot in old.iter() {
      self.line(level, &format!("{} = nil", s.register(slot)?.read()));
    }
    Ok(true)
  }

  pub(super) fn local_group<'a>(
    &mut self,
    body: &'a [Stmt],
    n: &Node,
    s: &Scope,
    id: &str,
    level: usize,
    site: Site,
  ) -> Result<Option<(Scope, &'a [Stmt])>> {
    if !n.readable_syntax() || self.choices.is_some() {
      return Ok(None);
    }
    let Some(group) = (PlanDeclaration { body, site }).plan((n, s)) else {
      return Ok(None);
    };
    let mut inner = s.clone();
    let reads = match site {
      Site::Function { reads } => reads,
      Site::Scoped {
        continuation_reads, ..
      } => continuation_reads | AnalyzeLocalReads.analyze(body),
      Site::Branch => AnalyzeLocalReads.analyze(body),
    };
    inner.name_unread_locals(n, group.slots, reads);
    // In Lua, none of the new names is in scope on the right of a
    // declaration. Emit dependent initializers as successive locals.
    let separate = group
      .initializers
      .iter()
      .any(|step| step.value.reads() & group.slots != Registers::EMPTY);
    let mut lines = Vec::new();
    let limit = self.layout_at(n, level, 0).remaining();
    for steps in group
      .initializers
      .chunks(if separate { 1 } else { MAX_BINDINGS })
    {
      let mut slots = Registers::EMPTY;
      let mut values = Vec::new();
      for step in steps {
        inner.name_declarations(step.slots, step.body);
        if let Some(stmt) = step.body.first() {
          inner.name_global_aliases(n, step.slots, stmt);
        }
        slots |= step.slots;
        values.push(step.value.as_ref().clone());
      }
      let names = slots
        .iter()
        .map(|r| inner.regs[r].as_str())
        .collect::<Vec<_>>()
        .join(", ");
      crate::simplify::simplify_assignment_padding(&mut values, slots.count(), &n.f.constants);
      let text = if matches!(values.as_slice(), [Nil | PaddedNil]) {
        format!("local {names}")
      } else {
        let scope = if separate { &inner } else { s };
        self.assignment(&format!("local {names} ="), &values, n, scope, id, level)?
      };
      if text.contains('\n') || limit.is_some_and(|limit| text.chars().count() > limit) {
        return Ok(None);
      }
      lines.push(text);
      inner.locals |= slots;
    }
    for line in lines {
      self.line(level, &line);
    }
    Ok(Some((inner, group.rest)))
  }
}
