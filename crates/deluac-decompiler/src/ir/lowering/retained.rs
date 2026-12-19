//! Recover source blocks preserved by the compiler after a terminal statement.

use super::super::{CloseKind, Expr, JumpSite, Lift, Stmt};
use super::{LowerRegion, RegionInput, RegionOutput};
use crate::bytecode::Op;
use crate::pass::Transform;
use crate::registers::Registers;
use crate::source::OptimizationLevel;

pub(in crate::ir) struct RetainDeadBlock {
  pub next: usize,
  pub end: usize,
  pub depth: usize,
  pub loop_exit: Option<usize>,
}

impl RetainDeadBlock {
  // A goto or return can skip a CLOSE that other arms still reach
  // through the iteration label. Keep its lexical boundary even when
  // it does not belong to an unreachable suffix.
  fn skipped_close(&self, lift: &Lift<'_>, body: &[Stmt]) -> Option<Stmt> {
    let pc = self.next;
    if pc + 1 != self.end {
      return None;
    }
    let (base, affected, live_after) = match body.last()? {
      Stmt::Goto {
        site: JumpSite {
          scope: Some(scope), ..
        },
        live,
        ..
      } if scope.lexical_pc == pc => (scope.base, scope.bindings(), *live & !scope.closed),
      Stmt::Goto { .. } | Stmt::Return { .. } => {
        lift.active_iteration_label(pc)?;
        let (Op::Close, base, ..) = lift.ins(pc)? else {
          return None;
        };
        (
          base,
          lift.captured_at(pc) & !Registers::below(base),
          lift.live_after_close(pc, self.end, base),
        )
      }
      _ => return None,
    };
    let slots = crate::simplify::captures(body) & affected;
    (slots != Registers::EMPTY).then_some(Stmt::Close {
      slots: Registers::EMPTY,
      pc,
      base,
      live_after,
      kind: CloseKind::Scope(slots),
    })
  }

  // A break may jump past separate lexical closes for the locals of
  // the body and the iterator itself. Assign each capture to the first
  // close that would have released it on the normal path.
  fn retain_break_closes(&self, lift: &Lift<'_>, body: &mut Vec<Stmt>) -> Option<()> {
    let start = self.next;
    let end = self.end;
    let (outer, closed) = match body.as_slice() {
      [.., Stmt::Close {
        pc, base, slots, ..
      }, Stmt::Break]
        if *pc + 2 == start =>
      {
        (*base, *slots)
      }
      [.., Stmt::Break] if lift.f.language.closing_variables => {
        let exit = lift.plain_jump_target(start.checked_sub(1)?)?;
        let (Op::Close, outer, ..) = lift.ins(exit)? else {
          return None;
        };
        (outer, Registers::ALL)
      }
      _ => return None,
    };
    // Validate the whole suffix before modifying the recovered block.
    let mut limit = usize::MAX;
    for pc in start..end {
      let (Op::Close, base, ..) = lift.ins(pc)? else {
        return None;
      };
      if base < outer || base >= limit {
        return None;
      }
      limit = base;
    }
    let live = lift.live_at(end);
    let mut pending = crate::simplify::captures(body) & closed & !Registers::below(limit);
    if pending == Registers::EMPTY {
      return None;
    }
    for pc in start..end {
      let base = lift.ins(pc).unwrap().1;
      let slots = pending & !Registers::below(base);
      pending &= !slots;
      if slots != Registers::EMPTY {
        body.push(Stmt::Close {
          slots,
          pc,
          base,
          live_after: live & !slots,
          kind: CloseKind::Scope(slots),
        });
      }
    }
    Some(())
  }
}

impl Transform<(&mut Lift<'_>, &mut Vec<Stmt>)> for RetainDeadBlock {
  type Output = ();

  fn apply(&self, (lift, body): (&mut Lift<'_>, &mut Vec<Stmt>)) {
    let Self {
      next,
      end,
      depth,
      loop_exit,
    } = *self;
    if let Some(close) = self.skipped_close(lift, body) {
      body.push(close);
      return;
    }
    // Even an unreachable CLOSE records the lifetime of captured
    // bindings. Recover it in readable output without lifting dead code.
    let return_close = next + 1 == end
      && matches!(body.last(), Some(Stmt::Return { .. }))
      && matches!(lift.ins(next), Some((Op::Close, ..)));
    let terminal_break = next > 0
      && matches!(body.last(), Some(Stmt::Break))
      && lift.terminal_goto(next - 1).is_some();
    if (lift.optimization == OptimizationLevel::Roundtrip || return_close || terminal_break)
      && next < end
      && matches!(body.last(), Some(Stmt::Return { .. } | Stmt::Break))
      && !lift.has_edge((0..next).chain(end..lift.f.code.len()), next..end)
    {
      if self.retain_break_closes(lift, body).is_some() {
        return;
      }
      let threaded = lift.threaded_arm_join(end, loop_exit);
      let mut statements_end = end;
      while statements_end > next
        && lift
          .ins(statements_end - 1)
          .is_some_and(|ins| ins.0 == Op::Close)
      {
        // The enclosing block will emit its own closes. A close skipped
        // by a forward arm belongs to that arm and must be lifted with it.
        let close = statements_end - 1;
        if close == next && statements_end == end {
          let base = lift.ins(close).unwrap().1;
          if matches!(body.last(), Some(Stmt::Return { .. })) {
            let captures = crate::simplify::captures(body);
            let live_after = lift.live_at(end);
            if captures.contains(base) && !live_after.contains(base) {
              // Keep the scope boundary when the return captures a local
              // whose register is available again at the branch join.
              break;
            }
            if base > 0 && !captures.contains(base) {
              let slots = captures & !(Registers::below(base) | live_after);
              if slots != Registers::EMPTY {
                // The close base can be an uncaptured local below the
                // captures whose lexical scope ends at this return.
                body.push(Stmt::Close {
                  slots,
                  pc: close,
                  base,
                  live_after,
                  kind: CloseKind::Scope(Registers::EMPTY),
                });
                return;
              }
            }
          }
        }
        let closes_skipped_arm = (next..close).any(|jump| {
          lift
            .skipped_arm_end(jump, end, |target| {
              if threaded == Some(target) {
                end
              } else {
                target
              }
            })
            .is_some_and(|target| target > close)
        });
        if closes_skipped_arm {
          break;
        }
        statements_end -= 1;
      }
      let saved = lift.attempt.checkpoint();
      if let Some(suffix) = LowerRetainedRange.apply(RegionInput {
        lift,
        start: next,
        end: statements_end,
        depth,
        loop_exit,
      }) {
        attach_suffix(body, suffix, lift.attempt.hidden_slots);
      } else {
        lift.attempt.restore(saved);
      }
    }
  }
}

pub(in crate::ir) struct FunctionOutput {
  pub statements: Vec<Stmt>,
  pub end: FunctionEnd,
}

pub(in crate::ir) enum FunctionEnd {
  Implicit,
  Retained,
  // An unreachable CLOSE followed by a return at the same register
  // level encloses all the scopes that preceded the explicit return.
  ClosingBlock(usize),
}

pub(in crate::ir) struct LowerFunction;

impl Transform<&mut Lift<'_>> for LowerFunction {
  type Output = Option<FunctionOutput>;

  fn apply(&self, lift: &mut Lift<'_>) -> Self::Output {
    let end = lift.f.code.len();
    let RegionOutput {
      statements: mut body,
      continuation: next,
    } = LowerRegion.apply(RegionInput {
      lift,
      start: 0,
      end,
      depth: 0,
      loop_exit: None,
    })?;
    let implicit_return = end.saturating_sub(1);
    if lift.optimization != OptimizationLevel::Roundtrip
      || next >= implicit_return
      || !matches!(body.last(), Some(Stmt::Return { .. }))
      || !matches!(lift.ins(implicit_return), Some((Op::Return, base, 1, 0, _)) if base==0 || lift.f.final_local_count()==Some(base))
      || !lift.graph.stays_in_prefix(next)
    {
      return Some(FunctionOutput {
        statements: body,
        end: FunctionEnd::Implicit,
      });
    }

    // A do block ending in RETURN still emits its lexical CLOSE. Its
    // captures come from the returning block, since execution never
    // reaches this instruction.
    if next + 1 == implicit_return {
      if let Some((Op::Close, base, ..)) = lift.ins(next) {
        let slots = crate::simplify::captures(&body) & !Registers::below(base);
        if slots != Registers::EMPTY {
          // Lua 5.4+ records the same level on the implicit RETURN.
          // Leave the body flat until we can place the enclosing block
          // around the shorter lifetimes recovered during simplification.
          // A merged declaration across that level still needs the
          // close pass to split its lower and upper bindings first.
          if lift.f.final_local_count() == Some(base)
            && !body.iter().any(|stmt| {
              stmt.local_initializer().is_some_and(|bindings| {
                bindings.contains(base) && bindings & Registers::below(base) != Registers::EMPTY
              })
            })
          {
            return Some(FunctionOutput {
              statements: body,
              end: FunctionEnd::ClosingBlock(base),
            });
          }
          body.push(Stmt::Close {
            slots,
            pc: next,
            base,
            live_after: Registers::EMPTY,
            kind: CloseKind::ReturnJoin,
          });
          return Some(FunctionOutput {
            statements: body,
            end: FunctionEnd::Retained,
          });
        }
      }
    }

    // The compiler keeps code after `do return ... end`. Lift each remaining
    // region in order, leaving the final implicit return for recompilation.
    if let Some(suffix) = LowerRetainedRange.apply(RegionInput {
      lift,
      start: next,
      end: implicit_return,
      depth: 0,
      loop_exit: None,
    }) {
      attach_suffix(&mut body, suffix, lift.attempt.hidden_slots);
      return Some(FunctionOutput {
        statements: body,
        end: FunctionEnd::Retained,
      });
    }
    Some(FunctionOutput {
      statements: body,
      end: FunctionEnd::Implicit,
    })
  }
}

// A constant-true arm may end with a direct return followed by an
// unreachable jump over the else arm. A second return assembled one
// slot higher tells us the first binding was still in scope.
fn attach_suffix(body: &mut Vec<Stmt>, mut suffix: Vec<Stmt>, hidden: Registers) {
  if let (
    Some(Stmt::Return {
      site: Some(first),
      values,
    }),
    Some(Stmt::If(test, yes, no)),
  ) = (body.last_mut(), suffix.first_mut())
  {
    if matches!(test.expr, Expr::Bool(true)) && yes.is_empty() {
      // An unreachable expression can read an earlier local. Its
      // binding has to survive the first return for recompilation.
      let mut live = crate::simplify::before(no, Registers::EMPTY, Registers::EMPTY);
      let start = first.instructions.end + 1;
      let prepared = match no.as_slice() {
        [Stmt::Return {
          site: Some(other), ..
        }] if other.instructions.start == start => Some(other.base),
        [Stmt::Set(to, _), .., Stmt::Return {
          site: Some(other), ..
        }] if to.range().is_some_and(|range| range.start == start)
          && matches!(to.as_slice(), [Expr::Reg(r)] if *r == other.base) =>
        {
          Some(other.base)
        }
        _ => None,
      };
      if let Some(base) = prepared {
        live |= Registers::below(base.min(first.base));
      }
      // The VM's loop controls occupy registers, but they are not
      // source locals that need a declaration before the loop.
      first.reserved |= live & !hidden;
      if prepared == Some(first.base + 1)
        && matches!(values.as_slice(), [Expr::Reg(r)] if *r == first.base)
      {
        values[0] = Expr::RetainedLocal(first.base);
        yes.extend(body.pop());
      }
    }
  }
  body.extend(suffix);
}

/// Resume after terminal statements to recover retained source in bytecode order.
pub(in crate::ir) struct LowerRetainedRange;

impl Transform<RegionInput<'_, '_>> for LowerRetainedRange {
  type Output = Option<Vec<Stmt>>;

  fn apply(&self, input: RegionInput<'_, '_>) -> Self::Output {
    let RegionInput {
      lift,
      mut start,
      end,
      depth,
      loop_exit,
    } = input;
    let mut body = Vec::new();
    while start < end {
      let saved = lift.attempt.checkpoint();
      let RegionOutput {
        statements,
        continuation: next,
      } = match LowerRegion.apply(RegionInput {
        lift,
        start,
        end,
        depth,
        loop_exit,
      }) {
        Some(region) => region,
        None if lift.attempt.graph_budget.is_none() => {
          // A dead block can still contain a branch threaded directly
          // to its enclosing loop's latch.
          lift.attempt.restore(saved);
          lift.attempt.graph_budget = Some(256 + 8 * (end - start));
          let lifted = LowerRegion.apply(RegionInput {
            lift,
            start,
            end,
            depth,
            loop_exit,
          });
          lift.attempt.graph_budget = None;
          lifted?
        }
        None => return None,
      };
      if next <= start {
        return None;
      }
      attach_suffix(&mut body, statements, lift.attempt.hidden_slots);
      start = next;
    }
    Some(body)
  }
}
