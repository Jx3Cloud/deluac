//! Recover source blocks preserved by the compiler after a terminal statement.

use super::super::{CloseKind, Lift, Stmt};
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

impl Transform<(&mut Lift<'_>, &mut Vec<Stmt>)> for RetainDeadBlock {
  type Output = ();

  fn apply(&self, (lift, body): (&mut Lift<'_>, &mut Vec<Stmt>)) {
    let Self {
      next,
      end,
      depth,
      loop_exit,
    } = *self;
    // An unconditional goto can leave the only lexical CLOSE of this
    // arm unreachable. Keep the scope boundary without executing a close.
    if let Some(Stmt::Goto { site, live, .. }) = body.last() {
      if let Some(scope) = site
        .scope
        .filter(|s| s.lexical_pc == next && next + 1 == end)
      {
        let bindings = scope.bindings() & crate::simplify::captures(body);
        if bindings != Registers::EMPTY {
          body.push(Stmt::Close {
            slots: Registers::EMPTY,
            pc: next,
            base: scope.base,
            live_after: *live,
            kind: CloseKind::Scope(bindings),
          });
        }
      }
      return;
    }
    if lift.optimization == OptimizationLevel::Roundtrip
      && next < end
      && matches!(body.last(), Some(Stmt::Return { .. } | Stmt::Break))
      && !lift.has_edge((0..next).chain(end..lift.f.code.len()), next..end)
    {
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
          // The break leaves the whole loop. The skipped CLOSE still
          // identifies the narrower lifetime of locals captured in this arm.
          if let [.., Stmt::Close {
            pc,
            base: outer,
            slots,
            ..
          }, Stmt::Break] = body.as_slice()
          {
            if *pc + 2 == close && *outer <= base {
              let bindings = *slots & crate::simplify::captures(body) & !Registers::below(base);
              if bindings != Registers::EMPTY {
                body.push(Stmt::Close {
                  slots: bindings,
                  pc: close,
                  base,
                  live_after: lift.live_at(end),
                  kind: CloseKind::Scope(bindings),
                });
                return;
              }
            }
          }
          // Lua 5.4 can jump straight to the generic loop's shared
          // close. The skipped lexical close still identifies the
          // declarations inside this break arm.
          if lift.f.language.closing_variables
            && matches!(body.last(), Some(Stmt::Break))
            && next > 0
            && lift.plain_jump_target(next - 1).is_some_and(
              |exit| matches!(lift.ins(exit),Some((Op::Close,outer,..)) if outer<=base),
            )
          {
            let slots = crate::simplify::captures(body) & !Registers::below(base);
            if slots != Registers::EMPTY {
              body.push(Stmt::Close {
                slots,
                pc: close,
                base,
                live_after: lift.live_at(end) & !slots,
                kind: CloseKind::Scope(slots),
              });
              return;
            }
          }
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
        body.extend(suffix);
      } else {
        lift.attempt.restore(saved);
      }
    }
  }
}

pub(in crate::ir) struct FunctionOutput {
  pub statements: Vec<Stmt>,
  pub retained_suffix: bool,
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
        retained_suffix: false,
      });
    }

    // A do block ending in RETURN still emits its lexical CLOSE. Its
    // captures come from the returning block, since execution never
    // reaches this instruction.
    if next + 1 == implicit_return {
      if let Some((Op::Close, base, ..)) = lift.ins(next) {
        let slots = crate::simplify::captures(&body) & !Registers::below(base);
        if slots != Registers::EMPTY {
          body.push(Stmt::Close {
            slots,
            pc: next,
            base,
            live_after: Registers::EMPTY,
            kind: CloseKind::ReturnJoin,
          });
          return Some(FunctionOutput {
            statements: body,
            retained_suffix: true,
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
      body.extend(suffix);
      return Some(FunctionOutput {
        statements: body,
        retained_suffix: true,
      });
    }
    Some(FunctionOutput {
      statements: body,
      retained_suffix: false,
    })
  }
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
      body.extend(statements);
      start = next;
    }
    Some(body)
  }
}
