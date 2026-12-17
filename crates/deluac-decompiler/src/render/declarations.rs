//! Rejoin short local declarations that the lifter split into separate writes.

use super::{names::AnalyzeLocalReads, Render, Scope};
use crate::ir::{Capture, Expr, LocalScopeEnd, Node, Stmt};
use crate::pass::{Analyze, Plan};
use crate::registers::{range, Registers};
use crate::source::OptimizationLevel;
use crate::Result;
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
  Function { reads: Registers },
  Branch,
}

const MAX_BINDINGS: usize = 4;

struct Initializer<'a> {
  slots: Registers,
  body: &'a [Stmt],
  value: &'a Expr,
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

impl<'a> Plan<(&Node<'_>, &Scope)> for PlanDeclaration<'a> {
  type Output = Option<Declaration<'a>>;

  fn plan(&self, (n, s): (&Node, &Scope)) -> Self::Output {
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
        value,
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
    if n.optimization != OptimizationLevel::Readable || self.choices.is_some() {
      return Ok(None);
    }
    let Some(group) = (PlanDeclaration { body, site }).plan((n, s)) else {
      return Ok(None);
    };
    let mut inner = s.clone();
    let reads = match site {
      Site::Function { reads } => reads,
      Site::Branch => AnalyzeLocalReads.analyze(body),
    };
    inner.name_unread_locals(n, group.slots, reads);
    let mut values = Vec::new();
    for step in group.initializers {
      inner.name_declarations(step.slots, step.body);
      values.push(step.value.clone());
    }
    let names = group
      .slots
      .iter()
      .map(|r| inner.regs[r].as_str())
      .collect::<Vec<_>>()
      .join(", ");
    crate::simplify::simplify_assignment_padding(&mut values, group.slots.count(), &n.f.constants);
    let text = if matches!(values.as_slice(), [Nil | PaddedNil]) {
      format!("local {names}")
    } else {
      self.assignment(&format!("local {names} ="), &values, n, s, id, level)?
    };
    if text.contains('\n')
      || self
        .layout_at(n, level, 0)
        .remaining()
        .is_some_and(|limit| text.chars().count() > limit)
    {
      return Ok(None);
    }
    self.line(level, &text);
    inner.locals |= group.slots;
    Ok(Some((inner, group.rest)))
  }
}
