//! An unused value can still be the last reference visible to a callback.
use super::{Condition, Expr, Registers, Stmt, Updates};
use crate::registers::slot;

impl Updates<'_, '_> {
  pub(super) fn discard_overwritten(&self, body: &mut Vec<Stmt>) {
    let parameters =
      Registers::below(usize::from(self.lift.f.signature.parameters)) & !self.protected;
    self.unobserved(body, parameters, Registers::EMPTY);
  }

  // On every path the old value must be replaced or the activation
  // must end before the next read, call or possible metamethod.
  fn unobserved(
    &self,
    body: &mut Vec<Stmt>,
    mut bound: Registers,
    mut dead: Registers,
  ) -> Registers {
    // Walk past initializers without removing them. Even when a local
    // is unread, its declaration may still reserve a slot for a call.
    let mut declarations = Vec::new();
    for (index, stmt) in body.iter().enumerate() {
      if let Some(slots) = stmt.local_initializer() {
        let new = slots & !(bound | self.protected);
        if new != Registers::EMPTY {
          declarations.push((index, new));
          bound |= new;
        }
      }
    }
    let mut removed = false;
    for (index, stmt) in body.iter_mut().enumerate().rev() {
      if let Some((_, slots)) = declarations.pop_if(|(at, _)| *at == index) {
        bound &= !slots;
        dead &= !slots;
      }
      dead = match stmt {
        Stmt::Return { values, .. } if values.iter().all(Expr::callback_free) => {
          bound & !stmt.free_registers()
        }
        Stmt::Set(to, values) if !to.declares_globals && to.attributes.is_empty() => {
          let ([Expr::Reg(r)], [value]) = (to.as_slice(), values.as_slice()) else {
            dead = Registers::EMPTY;
            continue;
          };
          let r = *r;
          let reads = value.reads();
          if !value.callback_free() {
            Registers::EMPTY
          } else if dead.contains(r)
            && bound.contains(r)
            && to.declaration.is_none()
            && self.direct(stmt).is_some()
          {
            *stmt = Stmt::Empty;
            removed = true;
            dead
          } else {
            (dead | (bound & slot(r))) & !reads
          }
        }
        Stmt::If(test, yes, no) => {
          let a = self.unobserved(yes, bound, dead);
          let b = self.unobserved(no, bound, dead);
          before_test(test, a & b)
        }
        Stmt::ElseIf(arms, tail) => {
          let mut rest = self.unobserved(tail, bound, dead);
          for (test, yes) in arms.iter_mut().rev() {
            let a = self.unobserved(yes, bound, dead);
            rest = before_test(test, a & rest);
          }
          rest
        }
        Stmt::Locals(slots, inner, _) => {
          self.unobserved(inner, bound & !*slots, dead & !*slots) & !*slots
        }
        // Do not assume an iteration executes or reaches the next one.
        Stmt::For(_, _, inner, _) | Stmt::Each(_, _, _, inner, _) | Stmt::Repeat(inner, ..) => {
          self.unobserved(inner, bound, Registers::EMPTY);
          Registers::EMPTY
        }
        Stmt::While(setup, _, inner, ..) => {
          self.unobserved(setup, bound, Registers::EMPTY);
          self.unobserved(inner, bound, Registers::EMPTY);
          Registers::EMPTY
        }
        Stmt::Empty => dead,
        _ => Registers::EMPTY,
      };
    }
    if removed {
      body.retain(|stmt| !matches!(stmt, Stmt::Empty));
    }
    dead
  }
}

fn before_test(test: &Condition, both: Registers) -> Registers {
  if test.can_use_arm_frame() && test.callback_free() && !test.retains_write() {
    both & !test.reads()
  } else {
    Registers::EMPTY
  }
}
