//! An unused value can still be the last reference visible to a callback.
use super::{Arity, Condition, Expr, Operation, RegisterCopy, Registers, Stmt, Updates, Value};
use crate::registers::slot;

// An overwrite can make the old value dead while the declaration must
// remain in scope for the new value. An entire binding can disappear
// only if every path ends or reuses its slot before it can be observed.
#[derive(Clone, Copy, Default)]
struct Unobserved {
  values: Registers,
  bindings: Registers,
}

impl Unobserved {
  fn before_test(test: &Condition, yes: Self, no: Self) -> Self {
    if !test.can_use_arm_frame() || !test.callback_free() || test.retains_write() {
      return Self::default();
    }
    let unused = !test.reads();
    Self {
      values: yes.values & no.values & unused,
      bindings: yes.bindings & no.bindings & unused,
    }
  }
}

impl Updates<'_, '_> {
  // A copy of an unchanged argument cannot keep its value alive longer
  // than the argument itself. Limit this to fresh slots at entry, before
  // a call or lookup could leave a reference in a temporary.
  pub(super) fn discard_parameter_copies(&self, body: &mut Vec<Stmt>, anchored: Registers) {
    // Removing a low local also shifts every subsequent call frame.
    if self.observes_top || anchored == Registers::EMPTY {
      return;
    }
    let first = self.lift.f.incoming_registers();
    let mut candidates = Registers::EMPTY;
    let mut n = 0;
    for (pc, stmt) in body.iter().enumerate() {
      let Some(copy) = RegisterCopy::read(self.lift, stmt) else {
        break;
      };
      if copy.pc != pc
        || copy.destination != first + pc
        || copy.source >= usize::from(self.lift.f.signature.parameters)
      {
        break;
      }
      n = pc + 1;
      if (anchored & !self.protected).contains(copy.source)
        && !(self.protected | self.lift.live_at(n)).contains(copy.destination)
      {
        candidates |= slot(copy.destination);
      }
    }
    if candidates == Registers::EMPTY || self.lift.has_external_entry(0, n) {
      return;
    }
    // The original bytecode and the reconstructed suffix must agree
    // that no later binding or temporary needs the destination.
    let Some(writes) = self.lift.graph.possible_writes(n..self.lift.f.code.len()) else {
      return;
    };
    let used = body[n..]
      .iter()
      .fold(writes, |regs, s| regs | s.free_registers());
    candidates &= !used;
    if candidates == Registers::EMPTY {
      return;
    }
    for dst in (candidates & !self.callers.visible(self.lift.f.id)).iter() {
      body[dst - first] = Stmt::Empty;
    }
    body.retain(|stmt| !matches!(stmt, Stmt::Empty));
  }

  pub(super) fn discard_overwritten(&self, body: &mut Vec<Stmt>) {
    let parameters =
      Registers::below(usize::from(self.lift.f.signature.parameters)) & !self.protected;
    self.unobserved(body, parameters, Unobserved::default());
  }

  // On every path the old value must be replaced or the activation
  // must end before the next read, call or possible metamethod.
  fn unobserved(
    &self,
    body: &mut Vec<Stmt>,
    mut bound: Registers,
    mut dead: Unobserved,
  ) -> (Unobserved, Registers) {
    // Even an unread declaration can reserve a slot for a call. Keep
    // the slot but omit a literal that every path replaces before use.
    let mut declarations = Vec::new();
    for index in 0..body.len() {
      if let Some(slots) = body[index].local_initializer() {
        let new = slots & !(bound | self.protected);
        if new != Registers::EMPTY {
          if self.replaced_literal(&body[index], new, body.get(index + 1)) {
            if let Stmt::Set(_, values) = &mut body[index] {
              values[0] = Expr::Nil;
            }
          }
          declarations.push((index, new));
          bound |= new;
        }
      }
    }
    let mut removed = false;
    let mut discarded = Registers::EMPTY;
    for (index, stmt) in body.iter_mut().enumerate().rev() {
      if let Some((_, slots)) = declarations.pop_if(|(at, _)| *at == index) {
        if slots & dead.bindings == slots {
          if let Some(call) = self.discard_call_results(stmt, slots) {
            *stmt = call;
            discarded |= slots;
          }
        }
        bound &= !slots;
        dead.values &= !slots;
        dead.bindings &= !slots;
      }
      dead = match stmt {
        Stmt::Return { values, site } if values.iter().all(Expr::callback_free) => {
          let reserved = site.as_ref().map_or(Registers::EMPTY, |s| s.reserved);
          let reserves_top = self.observes_top && !values.is_empty();
          let unused = !stmt.free_registers();
          Unobserved {
            values: bound & unused,
            // An earlier metamethod may see a temporary at the top of
            // the frame. A nonempty return can reserve that slot.
            bindings: if reserves_top {
              Registers::EMPTY
            } else {
              unused & !reserved
            },
          }
        }
        Stmt::Set(to, values) if !to.declares_globals && to.attributes.is_empty() => {
          let ([Expr::Reg(r)], [value]) = (to.as_slice(), values.as_slice()) else {
            dead = Unobserved::default();
            continue;
          };
          let r = *r;
          let reads = value.reads();
          if !value.callback_free() {
            Unobserved::default()
          } else if dead.values.contains(r)
            && bound.contains(r)
            && to.declaration.is_none()
            && self.direct(stmt).is_some()
          {
            *stmt = Stmt::Empty;
            removed = true;
            dead
          } else {
            Unobserved {
              values: (dead.values | (bound & slot(r))) & !reads,
              bindings: if self.observes_top {
                Registers::EMPTY
              } else {
                dead.bindings & !(reads | slot(r))
              },
            }
          }
        }
        Stmt::Call { .. } => {
          // A scoped result can be overwritten by the very next call.
          // An active local lies below that call's frame and must stay.
          let bindings = super::direct_call_frame(stmt).map_or(Registers::EMPTY, |(_, slots)| {
            slots & !stmt.free_registers()
          });
          Unobserved {
            values: Registers::EMPTY,
            bindings,
          }
        }
        Stmt::If(test, yes, no) => {
          let (a, _) = self.unobserved(yes, bound, dead);
          let (b, _) = self.unobserved(no, bound, dead);
          Unobserved::before_test(test, a, b)
        }
        Stmt::ElseIf(arms, tail) => {
          let (mut rest, _) = self.unobserved(tail, bound, dead);
          for (test, yes) in arms.iter_mut().rev() {
            let (a, _) = self.unobserved(yes, bound, dead);
            rest = Unobserved::before_test(test, a, rest);
          }
          rest
        }
        Stmt::Locals(slots, inner, _) => {
          dead.values &= !*slots;
          let (mut before, dropped) = self.unobserved(inner, bound & !*slots, dead);
          before.values &= !*slots;
          before.bindings &= !*slots;
          // The wrapper would otherwise introduce a bare declaration.
          // Retain any slot still used by a different statement here.
          if *slots & dropped != Registers::EMPTY {
            let used = inner
              .iter()
              .fold(Registers::EMPTY, |r, s| r | s.free_registers());
            *slots &= !dropped | used;
          }
          before
        }
        // Do not assume an iteration executes or reaches the next one.
        Stmt::For(_, _, inner, _) | Stmt::Each(_, _, _, inner, _) | Stmt::Repeat(inner, ..) => {
          self.unobserved(inner, bound, Unobserved::default());
          Unobserved::default()
        }
        Stmt::While(setup, _, inner, ..) => {
          self.unobserved(setup, bound, Unobserved::default());
          self.unobserved(inner, bound, Unobserved::default());
          Unobserved::default()
        }
        Stmt::Empty => dead,
        _ => Unobserved::default(),
      };
    }
    if removed {
      body.retain(|stmt| !matches!(stmt, Stmt::Empty));
    }
    (dead, discarded)
  }

  // Check the original result group as well as the recovered suffix.
  // A copy out of the group, a partial use, or an open call cannot be
  // changed to a zero-result call. Keep the entire expression in place.
  fn discard_call_results(&self, stmt: &mut Stmt, fresh: Registers) -> Option<Stmt> {
    let direct = stmt.call_initializer() == Some(fresh);
    let Stmt::Set(to, values) = stmt else {
      return None;
    };
    if !to.attributes.is_empty() || to.declares_globals || to.declaration.is_some() {
      return None;
    }
    // A short circuit can supply the same slot on the skipped edge.
    // Only a direct local test can turn into a guard without moving
    // other operands or evaluating a new expression.
    if !direct {
      let ([Expr::Reg(dst)], [Expr::Binary("and" | "or", test, call, None)]) =
        (to.as_slice(), values.as_slice())
      else {
        return None;
      };
      if !matches!(**test, Expr::Reg(_) | Expr::RetainedLocal(_))
        || !matches!(**call, Expr::Call(.., base) | Expr::Method(.., base) if base == *dst)
      {
        return None;
      }
    }
    let step = self.lift.graph.at(to.range()?.end.checked_sub(1)?)?;
    let Operation::Call {
      callee,
      results: Arity::Fixed(n),
      ..
    } = step.operation
    else {
      return None;
    };
    if callee < self.lift.f.incoming_registers()
      || to.first() != Some(&Expr::Reg(callee))
      || n != to.len()
      || self.observes_top && n > 1
      || self.lift.live_at(step.end) & fresh != Registers::EMPTY
      || self.callers.visible(self.lift.f.id) & fresh != Registers::EMPTY
    {
      return None;
    }
    if direct {
      Some(Stmt::Call {
        base: callee,
        expression: values.pop()?,
      })
    } else {
      crate::simplify::unused_effects(&values[0])
    }
  }

  fn replaced_literal(&self, stmt: &Stmt, new: Registers, next: Option<&Stmt>) -> bool {
    let Some(next @ (Stmt::If(..) | Stmt::ElseIf(..) | Stmt::Set(..))) = next else {
      return false;
    };
    let Some((dst, pc, Value::Constant(_) | Value::Bool(_))) = self.direct(stmt) else {
      return false;
    };
    // Check the original instruction and the reconstructed paths. A
    // skipped arm must still carry the old value to the continuation.
    // Unlike a copied object, a constant cannot lose its last reference
    // when a callback runs before the replacement.
    new.contains(dst)
      && !self.lift.live_at(pc + 1).contains(dst)
      && !crate::simplify::before(std::slice::from_ref(next), new, new).contains(dst)
  }
}
