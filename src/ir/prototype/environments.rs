//! A checked global is a use of the lexical _ENV binding. Track it even
//! when the debug table is absent and a closure inherits the binding.
use super::{slot, Expr, LocalScopeEnd, Node, Registers, Stmt};
use crate::func::UpvalueBinding;
use crate::ir::Capture::{self, Local, Up};
use crate::simplify::{before, captures};

pub(super) fn inherited(children: &[Node<'_>]) -> Vec<Capture> {
  let mut required = Vec::new();
  for child in children {
    let Some(bindings) = child.f.bindings else {
      continue;
    };
    for &env in &child.environments {
      let Up(index) = env else {
        continue;
      };
      let binding = match bindings.get(index) {
        Some(UpvalueBinding::Stack(r)) => Local(usize::from(*r)),
        Some(UpvalueBinding::Outer(r)) => Up(usize::from(*r)),
        None => continue,
      };
      if !required.contains(&binding) {
        required.push(binding);
      }
    }
  }
  required
}

fn environment(stmt: &Stmt) -> Option<Capture> {
  let Stmt::Set(lhs, _) = stmt else {
    return None;
  };
  if !lhs.declares_globals {
    return None;
  }
  let Expr::Field(table, _) = lhs.first()? else {
    return None;
  };
  match table.as_ref() {
    Expr::RetainedLocal(r) | Expr::Reg(r) => Some(Local(*r)),
    Expr::TableUpvalue(r) => Some(Up(*r)),
    _ => None,
  }
}

// A declaration in a nested block can require the same slot as an
// unrelated variable in its parent. Only propagate free bindings.
fn collect(body: &[Stmt], hidden: Registers, record: &mut impl FnMut(Capture)) {
  for stmt in body {
    if let Some(binding) = environment(stmt) {
      if !matches!(binding, Local(r) if hidden.contains(r)) {
        record(binding);
      }
    }
    match stmt {
      Stmt::Locals(inner, b, _) => collect(b, hidden | *inner, record),
      Stmt::For(_, _, b, _) | Stmt::Each(_, _, _, b, _) | Stmt::Repeat(b, ..) => {
        collect(b, hidden, record)
      }
      Stmt::If(_, a, b) | Stmt::While(a, _, b, _) => {
        collect(a, hidden, record);
        collect(b, hidden, record);
      }
      Stmt::ElseIf(arms, tail) => {
        for (_, a) in arms {
          collect(a, hidden, record);
        }
        collect(tail, hidden, record);
      }
      _ => {}
    }
  }
}

impl Node<'_> {
  pub(crate) fn local_environments(&self, body: &[Stmt]) -> Registers {
    let mut slots = Registers::EMPTY;
    if self.has_checked_globals {
      collect(body, Registers::EMPTY, &mut |env| {
        if let Local(r) = env {
          slots |= slot(r);
        }
      });
    }
    slots
  }

  pub(super) fn bind_environments(&mut self) {
    let Some(body) = self.body.as_mut() else {
      return;
    };
    let incoming = self.f.incoming_registers();
    split_reused_bindings(body);
    scope_environments(
      body,
      incoming,
      self.f.final_local_count().unwrap_or(incoming),
    );
    collect(body, Registers::EMPTY, &mut |env| {
      if !self.environments.contains(&env) {
        self.environments.push(env);
      }
    });
  }
}

// A previously recovered scope can cover two consecutive lifetimes
// when the second initializer reuses a slot without an intervening CLOSE.
fn split_reused_bindings(body: &mut Vec<Stmt>) {
  for i in (0..body.len()).rev() {
    let Stmt::Locals(bindings, inner, LocalScopeEnd::Inferred | LocalScopeEnd::BeforeReuse) =
      &mut body[i]
    else {
      continue;
    };
    if bindings.count() != 1 {
      continue;
    }
    let r = bindings.iter().next().unwrap();
    let Some(at) = inner.iter().position(|s| environment(s) == Some(Local(r))) else {
      continue;
    };
    let Some(pos) = inner[..at]
      .iter()
      .rposition(|s| s.local_initializer() == Some(*bindings))
    else {
      continue;
    };
    if pos > 0
      && captures(&inner[..pos]) & *bindings == Registers::EMPTY
      && before(&inner[pos..], Registers::EMPTY, Registers::ALL) & !Registers::below(r)
        == Registers::EMPTY
    {
      let second = Stmt::Locals(*bindings, inner.split_off(pos), LocalScopeEnd::BeforeReuse);
      body.insert(i + 1, second);
    }
  }
}

// Reusing the register after the last access must also restore the
// previous environment. Bound the interval by the next initializer
// or by the enclosing block's final register count.
fn scope_environments(body: &mut Vec<Stmt>, incoming: usize, final_count: usize) {
  let mut index = body.len();
  while index > 0 {
    index -= 1;
    let Some(Local(r)) = environment(&body[index]) else {
      continue;
    };
    if r < incoming {
      continue;
    }
    let init = |stmt: &Stmt| stmt.local_initializer() == Some(slot(r));
    let Some(start) = body[..index].iter().rposition(init) else {
      continue;
    };
    let higher = !Registers::below(r);
    let mut end = body.len();
    let mut live = Registers::EMPTY;
    for at in (index + 1..body.len()).rev() {
      live = before(&body[at..=at], live, Registers::ALL);
      if live & higher == Registers::EMPTY && (init(&body[at]) || r >= final_count) {
        end = at;
      }
    }
    let range = &body[start..end];
    if end == body.len()
      || before(range, Registers::EMPTY, Registers::ALL) & higher != Registers::EMPTY
      || captures(range) & higher != Registers::EMPTY
      || range
        .iter()
        .any(|s| s.free_registers() & !Registers::below(r + 1) != Registers::EMPTY)
    {
      continue;
    }
    let inner = body.drain(start..end).collect();
    body.insert(
      start,
      Stmt::Locals(slot(r), inner, LocalScopeEnd::BeforeReuse),
    );
    index = start;
  }
}
