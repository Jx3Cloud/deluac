//! Translate Lua 5.2 and 5.3 instructions into the register operations used by the
//! analysis passes. Serialization, listings and exact comparisons always use
//! the original words and prototype bindings.
use super::relocate::{emit_bindings, patch_jump};
use super::{decode_words, fields, jump_target, Op, Operand, Word, JUMP_BIAS};
use crate::dialect::SourceDialect;
use crate::func::{Function, UpvalueBinding};
use crate::{Error, Result};
use std::collections::{BTreeMap, BTreeSet};

fn jump_forward(skip: usize) -> Word {
  let mut word = Word::abc(Op::Jmp, 0, 0, 0);
  word.set_bx(JUMP_BIAS as usize + skip);
  word
}

// Lua 5.2 and 5.3 close captured locals on both paths of a repeat test.
// On failure the closing JMP goes back to the loop head. On success
// another closing JMP falls through to the next statement.
fn repeat_closes(words: &[Word], pc: usize, base: usize, target: usize) -> bool {
  if base == 0 || target >= pc || !words[pc - 1].op.is_plain_test() {
    return false;
  }
  let Some((Op::JmpClose, level, ..)) = words.get(pc + 1).copied().map(fields) else {
    return false;
  };
  if level == base && jump_target(words, pc + 1) == Some(pc + 2) {
    return true;
  }
  // At the end of an outer loop, the success edge can be threaded
  // through the outer closing jump. The duplicated target and level
  // prove that falling through to that jump closes the same locals.
  level > 0
    && level <= base
    && matches!(words.get(pc + 2).copied().map(fields), Some((Op::JmpClose, other, ..)) if other == level)
    && jump_target(words, pc + 1)
      .is_some_and(|to| to < target && jump_target(words, pc + 2) == Some(to))
}

// Every false edge of a compound until can close the same locals and
// jump to the same header. Share the final restart CLOSE so the graph
// keeps a single latch. Distinct headers or close levels stay separate.
#[derive(Default)]
struct RepeatRestart {
  last: usize,
  jumps: Vec<usize>,
}

fn repeat_restarts(words: &[Word]) -> BTreeMap<(usize, usize), RepeatRestart> {
  let mut groups = BTreeMap::new();
  let mut latches = BTreeSet::new();
  for (pc, &word) in words.iter().enumerate().rev() {
    let (Op::JmpClose, level, ..) = fields(word) else {
      continue;
    };
    let Some(head) = jump_target(words, pc).filter(|&head| head < pc) else {
      continue;
    };
    // A conditional goto at the end of an arm can have the same
    // two closes. A later unconditional latch already restarts that
    // loop, so retain this jump as a transfer inside its body.
    if level == 0 && !words[pc - 1].op.is_test() {
      latches.insert(head);
    } else if !latches.contains(&head) && repeat_closes(words, pc, level, head) {
      groups
        .entry((head, level))
        .or_insert_with(|| RepeatRestart {
          last: pc,
          ..Default::default()
        });
    }
  }
  groups
}

// Only instructions that start a value in a register can establish
// the base of a local declaration. A call may discard all its results.
fn initializer_base(word: Word) -> Option<usize> {
  match fields(word) {
    (op, dst, ..) if op.starts_value() => Some(dst),
    (Op::Call, dst, _, results, _) if results != 1 => Some(dst),
    _ => None,
  }
}

struct LoopClose {
  start: usize,
  // The first slot after the iterator variables.
  inner_base: usize,
  branches: Vec<BranchClose>,
  initialized: Option<usize>,
  captured_above: Option<usize>,
}

// A write in a later arm can hide a previous capture. A jump in
// the first arm must still reach the loop body's own close before
// the iterator close, unless that arm has already closed its locals.
impl LoopClose {
  fn closes_body(
    &self,
    words: &[Word],
    captures: &[Option<usize>; 256],
    pc: usize,
    level: usize,
    target: usize,
  ) -> bool {
    let closes = |at| closes_at(words, at, level, target);
    level != 0
      && level <= self.inner_base
      && self.branches.is_empty()
      && target > pc + 3
      && (pc == 0 || !closes(pc - 1))
      && closes(target - 1)
      && closes(target - 2)
      && !closes(target - 3)
      && captures[self.inner_base..]
        .iter()
        .flatten()
        .any(|&at| at >= self.start)
  }
}

fn closes_at(words: &[Word], pc: usize, level: usize, target: usize) -> bool {
  matches!(words.get(pc).copied().map(fields), Some((Op::JmpClose,a,..)) if a==level)
    && jump_target(words, pc) == Some(target)
}

struct BranchClose {
  entry: usize,
  base: usize,
  close: usize,
}

// Lua threads the closing jumps of nested arms through the loop body
// and sometimes the iterator close. They all acquire the same level.
// Match those jumps from the inside out to arms whose initializers
// separate captured locals on both sides of a register boundary.
fn loop_branch_closes(
  words: &[Word],
  captures: &[Option<usize>; 256],
  start: usize,
  end: usize,
  first: usize,
  level: usize,
) -> Vec<BranchClose> {
  let closes_body = |pc| closes_at(words, pc, level, end);
  let body = end - 1 - usize::from(level != first + 1);
  let inner = (start..body)
    .rev()
    .take_while(|&pc| closes_body(pc) && (pc == 0 || !words[pc - 1].op.is_test()))
    .last()
    .unwrap_or(body);
  if inner == body || !closes_body(body) {
    return Vec::new();
  }
  let mut branches = Vec::new();
  let mut upper = 256;
  for pc in (start + 1..inner).rev().filter(|&pc| closes_body(pc)) {
    // An explicit transfer out of a nested block leaves its lexical
    // close on the fallthrough path, just before the next declaration.
    let mut entry = pc + 1;
    if matches!(fields(words[entry]), (Op::JmpClose, a, ..) if a > level)
      && jump_target(words, entry) == Some(entry + 1)
    {
      entry += 1;
    }
    let Some(base) = initializer_base(words[entry]) else {
      continue;
    };
    // If the first new declaration is itself captured, a second
    // declaration can open the inner block before the same closure.
    let base = if base >= first
      && base + 1 < upper
      && captures[base].is_some_and(|at| at > entry)
      && captures[first..base].iter().flatten().all(|&at| at < start)
      && initializer_base(words[entry + 1]) == Some(base + 1)
    {
      base + 1
    } else {
      base
    };
    if base > first
      && base < upper
      && captures[first..base]
        .iter()
        .flatten()
        .any(|&at| at >= start)
      && captures[base..upper].iter().flatten().any(|&at| at > pc)
    {
      let close = inner + branches.len();
      branches.push(BranchClose { entry, base, close });
      if close + 1 == body {
        return branches;
      }
      upper = base;
    }
  }
  // Without a complete set of boundaries, keep the shared body close.
  Vec::new()
}

fn record_captures(f: &Function, child: usize, pc: usize, captures: &mut [Option<usize>; 256]) {
  if let Some(child) = f.children.get(child) {
    for binding in child.bindings.iter().flatten() {
      if let UpvalueBinding::Stack(r) = binding {
        captures[usize::from(*r)] = Some(pc);
      }
    }
  }
}

fn is_iterator_step(words: &[Word], pc: usize) -> bool {
  matches!(
    words.get(pc).map(|w| w.op),
    Some(Op::ForLoop | Op::TForCall)
  )
}

// A loop closing its variables and its body can have two JMPs with the
// same close level. Track the first body slot separately, so an earlier
// guard can skip a narrower scope nested inside the loop.
fn loop_closes(f: &Function, words: &[Word]) -> BTreeMap<usize, LoopClose> {
  let mut last_capture = [None; 256];
  let mut closes = BTreeMap::new();
  for (pc, &word) in words.iter().enumerate() {
    let (op, base, _, count, bx) = fields(word);
    let (first_local, latch) = match op {
      Op::Closure => {
        record_captures(f, bx, pc, &mut last_capture);
        continue;
      }
      Op::ForLoop => (base + 4, pc),
      Op::TForCall => (base + 3 + count, pc + 1),
      _ => continue,
    };
    if pc < 2 || first_local >= 256 {
      continue;
    }
    let (Op::JmpClose, level, ..) = fields(words[pc - 1]) else {
      continue;
    };
    if let Some(start) = jump_target(words, latch) {
      if level != base + 4 && level != first_local + 1 {
        continue;
      }
      let branches = loop_branch_closes(words, &last_capture, start, pc, first_local, level);
      if level == first_local + 1 && branches.is_empty() {
        continue;
      }
      // A guard can run after the binding was initialized but before
      // the closure captures it. Conversely an earlier arm can have
      // used this same slot as a temporary before it became a local.
      let initialized = last_capture
        .iter()
        .enumerate()
        .skip(first_local)
        .find_map(|(slot, at)| {
          let at = at.filter(|&at| at >= start)?;
          (start..at)
            .rev()
            .find(|&pc| initializer_base(words[pc]) == Some(slot))
        });
      // An uncaptured local may occupy the first slot. A capture above
      // it can still prove that a later guard leaves the body scope.
      let captured_above = last_capture[first_local + 1..]
        .iter()
        .flatten()
        .copied()
        .filter(|&at| at >= start)
        .min();
      closes.insert(
        pc,
        LoopClose {
          start,
          inner_base: first_local,
          branches,
          initialized,
          captured_above,
        },
      );
    }
  }
  closes
}

// A scope inside a conditional arm can end just before the JMP over
// the else arm. Both jumps may close upvalues and lead to the same join.
// Keep the first close in the arm and route its early exits through it.
#[derive(Clone, Copy)]
enum ArmExit {
  Jump(usize),
  Close(usize),
}

// When both exits close locals, jump threading can replace the inner
// close level with the outer one. Look for an arm that allocates locals
// above that level and actually captures one of them within the arm.
fn nested_arm_base(
  words: &[Word],
  captures: &[Option<usize>; 256],
  first: usize,
  close: usize,
  outer: usize,
  sibling: Option<(&Function, &[Word])>,
) -> Option<usize> {
  if first >= close {
    return None;
  }
  // An assignment to an enclosing binding can precede the first local.
  let inner = words[first..close]
    .iter()
    .copied()
    .map_while(initializer_base)
    .find(|&dst| dst >= outer)?;
  (inner > outer
    && captures[inner..].iter().flatten().any(|&pc| pc >= first)
    && (captures[outer..inner].iter().any(Option::is_some)
      || sibling.is_some_and(|(f, arm)| captures_outer(f, arm, outer, inner))))
  .then_some(inner)
}

// The first capture of an enclosing local may occur in the else arm.
// Only count a binding below that arm's fresh slots, before any branch
// or write could have replaced the enclosing value.
fn captures_outer(f: &Function, sibling: &[Word], outer: usize, inner: usize) -> bool {
  for &word in sibling {
    if initializer_base(word).is_none_or(|base| base < inner)
      || matches!(fields(word), (Op::LoadBool, _, _, 1, _))
    {
      break;
    }
    let (Op::Closure, _, _, _, child) = fields(word) else {
      continue;
    };
    if f.children.get(child).is_some_and(|child| {
      child.bindings.iter().flatten().any(|binding| {
        matches!(binding, UpvalueBinding::Stack(slot) if (outer..inner).contains(&usize::from(*slot)))
      })
    }) {
      return true;
    }
  }
  false
}

// Three or more consecutive jumps can all be patched to the outermost
// close level. Match inner scopes to their guards from the inside out.
// Multiple tests at one base can belong to a single compound guard.
fn closing_arm_chain(
  words: &[Word],
  captures: &[Option<usize>; 256],
  starts: &[usize],
  penultimate: usize,
  level: usize,
) -> Option<BTreeMap<usize, (usize, usize)>> {
  let join = penultimate + 2;
  let begin = (0..penultimate)
    .rev()
    .take_while(|&pc| {
      matches!(fields(words[pc]), (Op::JmpClose, k, ..) if k == level)
        && jump_target(words, pc) == Some(join)
        && (pc == 0 || !words[pc - 1].op.is_test())
    })
    .last()?;
  let count = penultimate + 1 - begin;
  let mut levels = Vec::new();
  for &first in starts.iter().rev() {
    let Some(base) = nested_arm_base(words, captures, first, begin, level - 1, None) else {
      continue;
    };
    if levels.last().is_some_and(|&(_, prev)| base >= prev) {
      continue;
    }
    levels.push((first, base));
    if levels.len() == count {
      break;
    }
  }
  // An intervening do block has no guard. It needs a captured local
  // of its own and a lower capture that survives until the outer arm
  // ends. Split after the lower capture, retaining uncaptured locals.
  if levels.len() + 1 == count && levels.len() >= 2 {
    let (_, inner) = levels[0];
    let (first, outer) = levels[1];
    let mut captured = (outer..inner)
      .rev()
      .filter(|&slot| captures[slot].is_some_and(|at| at >= first));
    captured.next()?;
    let boundary = captured.next()? + 1;
    levels.insert(1, (first, boundary));
  }
  (levels.len() == count).then(|| (begin..=penultimate).zip(levels).collect())
}

// A lexical close after an unconditional exit is unreachable from
// the arm's fallthrough. Sharing it with the guard would erase the
// transfer on the other edge (for example, a goto followed by break).
fn skipped_close(words: &[Word], pc: usize, close: usize) -> bool {
  pc > 0
    && words[pc - 1].op.is_plain_test()
    && close == pc + 2
    && matches!(fields(words[pc + 1]), (Op::JmpClose, a, ..) if a > 0)
    && jump_target(words, pc + 1).is_some_and(|target| target > close + 1)
}

// Jump threading can leave an ordinary jump over an else arm
// immediately after two exits to the same iteration.
fn skips_else(words: &[Word], arms: &BTreeMap<usize, usize>, jump: usize, end: usize) -> bool {
  matches!(
    words.get(jump).copied().map(fields),
    Some((Op::JmpClose, 0, ..))
  ) && arms.contains_key(&(jump + 1))
    && jump_target(words, jump).is_some_and(|join| join > jump + 1 && join < end)
}

fn arm_closes(
  f: &Function,
  words: &[Word],
  loops: &BTreeMap<usize, LoopClose>,
) -> BTreeMap<usize, ArmExit> {
  // The last test that skips an arm identifies its first instruction.
  let mut arms = BTreeMap::new();
  let mut guards = BTreeMap::new();
  let mut nested = BTreeMap::new();
  let mut shared = BTreeMap::new();
  let mut captures = [None; 256];
  for (pc, &word) in words.iter().enumerate() {
    let (op, level, _, _, bx) = fields(word);
    if op == Op::Closure {
      record_captures(f, bx, pc, &mut captures);
    }
    if op != Op::JmpClose {
      continue;
    }
    let Some(target) = jump_target(words, pc) else {
      continue;
    };
    if loops
      .get(&target)
      .is_some_and(|scope| scope.closes_body(words, &captures, pc, level, target))
    {
      shared.insert(pc, ArmExit::Jump(target - 2));
    }
    if pc > 0 && words[pc - 1].op.is_test() {
      if target > pc + 1 {
        arms.insert(target, pc + 1);
      }
      // A failed guard can be threaded through the close of its
      // enclosing while loop to the backward jump at its end.
      if level != 0 && (target > pc + 1 || target < pc) {
        guards
          .entry((level, target))
          .or_insert_with(Vec::new)
          .push(pc + 1);
      }
      continue;
    }
    // A jump over an else arm also marks the start of that arm.
    if level != 0 && arms.contains_key(&(pc + 1)) {
      guards
        .entry((level, target))
        .or_insert_with(Vec::new)
        .push(pc + 1);
    }
    if level == 0 || !closes_at(words, pc + 1, level, target) {
      continue;
    }
    // A guard can bypass both closes, even when a third jump skips
    // the else arm. Otherwise the guard can target the else arm itself.
    let ends_scope = target == pc + 2 && !loops.contains_key(&target)
      || (target > pc + 3 || target < pc)
        && matches!(
          words.get(pc + 2).copied().map(fields),
          Some((Op::JmpClose, 0, ..))
        )
        && jump_target(words, pc + 2) == Some(target);
    if target == pc + 2 && !loops.contains_key(&target) {
      if let Some(chain) = guards
        .get(&(level, target))
        .and_then(|starts| closing_arm_chain(words, &captures, starts, pc, level))
      {
        nested.extend(chain);
        continue;
      }
    }
    let scope = |&first: &usize, sibling| {
      nested_arm_base(words, &captures, first, pc, level - 1, sibling).map(|inner| (first, inner))
    };
    let inner = if ends_scope {
      guards
        .get(&(level, target))
        .and_then(|starts| starts.iter().rev().find_map(|first| scope(first, None)))
    } else if target < pc || target > pc + 3 {
      let end = if target < pc { words.len() } else { target };
      // A local do block can fall through to a goto at the end of a
      // then arm. After threading both closing jumps to the iterator,
      // the ordinary jump over the else arm is still present.
      let next = pc + 2 + usize::from(skips_else(words, &arms, pc + 2, end));
      let sibling = words.get(next..end).map(|arm| (f, arm));
      arms.get(&next).and_then(|first| {
        scope(first, sibling).or_else(|| {
          // A fresh arm local can reuse the loop's first free
          // register when both jumps lead back to the header.
          let base = level - 1;
          (target < pc
            && *first < pc
            && captures[base].is_some_and(|at| at >= *first)
            && initializer_base(words[*first]) == Some(base))
          .then_some((*first, base))
        })
      })
    } else {
      None
    };
    if let Some(entry) = inner {
      // A redundant jump between the arm and loop closes can be
      // the fallthrough transfer over an empty else block.
      let before_else = target < pc
        && pc > 0
        && (pc == 1 || !words[pc - 2].op.is_test())
        && closes_at(words, pc - 1, level, target);
      nested.insert(pc - usize::from(before_else), entry);
    }
  }
  let mut exits: BTreeMap<_, Vec<(Option<usize>, usize)>> = BTreeMap::new();
  for (pc, &word) in words.iter().enumerate().rev() {
    let (Op::JmpClose, base, ..) = fields(word) else {
      continue;
    };
    if base == 0 {
      continue;
    }
    let Some(target) = jump_target(words, pc).filter(|t| *t != pc + 1) else {
      continue;
    };
    let paired = pc > 0 && words[pc - 1].op.is_test();
    // Nested arms can share both the close level and the target.
    // Once we pass the inner guard, earlier exits use the outer close.
    let active = exits.entry((base, target)).or_default();
    while active
      .last()
      .is_some_and(|(first, _)| first.is_some_and(|start| pc < start))
    {
      active.pop();
    }
    if let Some(&(first, close)) = active.last() {
      if (first.is_some() || paired) && !skipped_close(words, pc, close) {
        // An unconditional transfer immediately before the arm's
        // own close can skip it and share the iterator's outer close.
        let destination =
          if !paired && close == pc + 1 && target > close + 1 && is_iterator_step(words, target) {
            target - 1
          } else {
            close
          };
        shared.insert(pc, ArmExit::Jump(destination));
      }
    }
    if let Some(&(first, inner)) = nested.get(&pc) {
      active.push((Some(first), pc));
      shared.insert(pc, ArmExit::Close(inner));
      continue;
    }
    if paired || jump_target(words, pc + 1) != Some(target) {
      continue;
    }
    match words.get(pc + 1).copied().map(fields) {
      Some((Op::JmpClose, 0, ..)) if target < pc => {
        // A close immediately before the jump over an else arm
        // belongs to that arm, even if the other arm closes the same slots.
        if arms.contains_key(&(pc + 2)) || skips_else(words, &arms, pc + 2, words.len()) {
          shared.remove(&pc);
        }
        // Exits threaded to a while loop's head still pass through the
        // last close immediately before the unconditional back edge.
        active.push((Some(target + 1), pc));
      }
      Some((Op::JmpClose, 0, ..)) => {
        // The instruction after the plain jump starts the else arm.
        // Any branch inside the skipped region can share the close,
        // including a plain jump after an assignment or a call.
        active.push((arms.get(&(pc + 2)).copied(), pc));
      }
      Some((Op::JmpClose, other, ..)) if base == other && target > pc + 3 => {
        if let (Some(&first), Some(scope)) = (arms.get(&(pc + 2)), loops.get(&target)) {
          active.push((Some(first), pc));
          shared.insert(pc, ArmExit::Close(scope.inner_base));
        }
      }
      _ => {}
    }
  }
  shared
}

// A Lua 5.2 or 5.3 JMP with A > 0 closes registers from A - 1 on the taken
// edge only. Emit the corresponding CLOSE and return the destination of
// the following JMP, or None when control can fall through.
fn emit_close(
  words: &[Word],
  pc: usize,
  a: usize,
  target: usize,
  loop_close: Option<&LoopClose>,
  code: &mut Vec<Word>,
  start: &mut Option<usize>,
) -> Result<Option<usize>> {
  let paired = pc > 0 && words[pc - 1].op.is_test();
  // Lua may thread a scope's closing jump through the jump at the end
  // of an if arm. The latter is still present in the instruction stream.
  let threaded = words
    .get(pc + 1)
    .is_some_and(|&next| matches!(fields(next), (Op::JmpClose, 0, ..)))
    && jump_target(words, pc + 1) == Some(target);
  // Share a final close at the join unless the next instruction is
  // already the jump over an else arm.
  let closes_at = |from| closes_at(words, from, a, target);
  // A break out of a repeat must bypass the until test's own
  // closing edges, even when the exit closes exactly the same slots.
  let until_exit = || {
    matches!(fields(words[target - 2]), (Op::JmpClose, level, ..) if level == a)
      && jump_target(words, target - 2)
        .is_some_and(|head| head <= pc && repeat_closes(words, target - 2, a, head))
  };
  if target > pc + 1
    && closes_at(target - 1)
    && !skipped_close(words, pc, target - 1)
    && !until_exit()
  {
    let double = closes_at(target - 2);
    // Adjacent closing jumps can delimit a branch, the loop body and
    // the iterator variables. A guard can bypass the narrower scope
    // when no corresponding upvalue has been captured on its path.
    let standalone = |at: usize| at == 0 || !words[at - 1].op.is_test();
    if double && standalone(target - 2) {
      if let Some(scope) = loop_close {
        let nested = target >= 3 && closes_at(target - 3) && standalone(target - 3);
        let inner = target - if nested { 3 } else { 2 };
        if let Some(outer) = scope.branches.last() {
          let branch = scope.branches.iter().find(|b| pc >= b.entry);
          let close = branch.map_or(outer.close + 1, |b| b.close);
          if pc < close {
            return Ok(Some(close));
          }
          let base = scope
            .branches
            .iter()
            .find(|b| pc == b.close)
            .map_or(scope.inner_base, |b| b.base);
          code.push(Word::abc(Op::Close, base, 0, 0));
          return Ok(None);
        }
        // A captured body local initialized before a guard needs its
        // own scope outside the arm. Otherwise the extra jump before
        // the arm and iterator closes can be an explicit transfer.
        if nested
          && pc == inner
          && scope.initialized.is_some_and(|init| {
            init < pc && !(init + 1..pc).any(|at| !standalone(at) && closes_at(at))
          })
        {
          return Ok(Some(target - 1));
        }
        if pc >= inner {
          code.push(Word::abc(Op::Close, scope.inner_base, 0, 0));
          return Ok(None);
        }
        let entered = scope.captured_above.is_some_and(|at| at < pc)
          || !nested && scope.initialized.is_some_and(|at| at < pc);
        return Ok(Some(if entered { inner } else { inner + 1 }));
      }
      // A conditional can close its own locals immediately before a
      // second jump closes the enclosing block.
      if pc == target - 2 {
        code.push(Word::abc(Op::Close, a - 1, 0, 0));
        // A transfer to the next iteration can skip the block's own
        // closing jump even when there is no intervening code. Keep
        // that edge distinct from two consecutive fallthrough closes.
        return Ok(is_iterator_step(words, target).then_some(target));
      }
      return Ok(Some(target - 1));
    }
    if paired || !threaded && !double {
      return Ok(Some(target - 1));
    }
  }
  if paired {
    let test = words[pc - 1].op;
    if test == Op::TestSet {
      // TESTSET copies a register on just one path. Preserve its polarity.
      code.push(jump_forward(1));
    } else {
      // Invert the test to skip over CLOSE and its following JMP.
      let condition = code.last_mut().ok_or(Error::MissingJumpTest { pc })?;
      let (op, a, b, c, _) = fields(*condition);
      *condition = if op == Op::Test {
        Word::abc(op, a, b, c ^ 1)
      } else {
        Word::abc(op, a ^ 1, b, c)
      };
    }
    code.push(jump_forward(2));
    *start = Some(code.len());
  }
  code.push(Word::abc(Op::Close, a - 1, 0, 0));
  Ok((paired || (target != pc + 1 && !threaded)).then_some(target))
}

pub(super) fn normalize(
  f: &Function,
  language: SourceDialect,
  environment: Option<usize>,
) -> Result<(Vec<Word>, Vec<Option<usize>>)> {
  let words = decode_words(f)?;
  let loops = loop_closes(f, &words);
  let arms = arm_closes(f, &words, &loops);
  let mut repeats = repeat_restarts(&words);
  let mut starts = vec![None; words.len() + 1];
  let mut jumps = Vec::new();
  let mut code = Vec::with_capacity(words.len());
  let global = |up: usize, key: usize| -> Option<usize> {
    if Some(up) != environment {
      return None;
    }
    let k = Operand::decode(key).constant()?;
    let name = f.constants.get(k)?.as_string()?;
    language.global_identifier(name).map(|_| k)
  };
  let mut pc = 0;
  while let Some(&word) = words.get(pc) {
    let (op, a, b, c, bx) = fields(word);
    starts[pc] = Some(code.len());
    match op {
      _ if word.has_extra() => {
        // Decoding has validated the payload. Keep its offset out of the jump map.
        code.extend([word, words[pc + 1]]);
        pc += 1;
      }
      Op::LoadNilCount => {
        if a + b >= 256 {
          return Err(Error::InvalidLoadNilRange { pc });
        }
        code.push(Word::abc(Op::LoadNil, a, a + b, 0));
      }
      Op::GetTabUp => code.push(match global(b, c) {
        Some(name) => Word::abc(Op::GetGlobal, a, 0, name),
        None => word,
      }),
      Op::SetTabUp => code.push(match global(a, b) {
        Some(name) if c < Operand::RK_LIMIT => Word::abc(Op::SetGlobal, c, 0, name),
        _ => word,
      }),
      Op::JmpClose | Op::ForLoop | Op::ForPrep | Op::TForJump => {
        let mut target = jump_target(&words, pc).ok_or(Error::InvalidJumpOffset { pc })?;
        if op == Op::JmpClose && target < pc && a > 0 && words[pc - 1].op.is_plain_test() {
          if let Some(group) = repeats
            .get_mut(&(target, a))
            .filter(|group| pc <= group.last)
          {
            if !repeat_closes(&words, pc, a, target) {
              group.jumps.push(code.len());
              code.push(Word::abc(Op::Jmp, 0, 0, 0));
              pc += 1;
              continue;
            }
            // True edges reach the first CLOSE, false edges the second.
            let close = Word::abc(Op::Close, a - 1, 0, 0);
            code.push(jump_forward(2));
            starts[pc + 1] = Some(code.len());
            code.extend([close, jump_forward(2)]);
            let restart = code.len();
            for at in group.jumps.drain(..) {
              patch_jump(&mut code, at, restart)?;
            }
            code.push(close);
            jumps.push((code.len(), target));
            let mut back = Word::abc(Op::Jmp, 0, 0, 0);
            back.origin = super::WordOrigin::RepeatRestart;
            code.push(back);
            pc += 2;
            continue;
          }
        }
        let (jump, base) = match op {
          Op::JmpClose => {
            let mut level = 0;
            if let Some(&exit) = arms.get(&pc) {
              match exit {
                ArmExit::Jump(close) => target = close,
                ArmExit::Close(base) => {
                  code.push(Word::abc(Op::Close, base, 0, 0));
                  pc += 1;
                  continue;
                }
              }
            } else if a > 0 {
              let Some(destination) = emit_close(
                &words,
                pc,
                a,
                target,
                loops.get(&target),
                &mut code,
                &mut starts[pc],
              )?
              else {
                pc += 1;
                continue;
              };
              // A TEST that already closes locals can share the next
              // CLOSE. Keep its jump level so value recovery can tell
              // it apart from a plain jump to the closing instruction.
              if pc > 0
                && words[pc - 1].op == Op::Test
                && destination > pc
                && destination + 1 == target
              {
                level = a;
              }
              target = destination;
            }
            (Op::Jmp, level)
          }
          Op::TForJump => {
            if pc == 0 || !matches!(fields(words[pc-1]), (Op::TForCall, base, ..) if base + 2 == a)
            {
              return Err(Error::UnpairedIteratorLoop { pc });
            }
            (Op::Jmp, 0)
          }
          _ => (op, a),
        };
        jumps.push((code.len(), target));
        let mut branch = Word::abc(jump, base, 0, 0);
        if op == Op::JmpClose && a > 0 {
          branch.origin = super::WordOrigin::ClosingJump {
            shared: starts[pc] == Some(code.len()),
          };
        }
        code.push(branch);
      }
      Op::TForCall => {
        if words.get(pc + 1).is_none_or(|w| w.op != Op::TForJump) {
          return Err(Error::UnpairedIteratorCall { pc });
        }
        code.push(Word::abc(Op::TForLoop, a, 0, c));
      }
      Op::Closure => {
        code.push(word);
        emit_bindings(f, bx, &mut code)?;
      }
      Op::ExtraArg | Op::ExtraConstant | Op::Block => return Err(Error::UnexpectedPayload { pc }),
      _ => code.push(word),
    }
    pc += 1;
  }
  starts[pc] = Some(code.len());
  for (at, dest) in jumps {
    let target = starts
      .get(dest)
      .copied()
      .flatten()
      .ok_or(Error::InvalidJumpTarget { target: dest })?;
    patch_jump(&mut code, at, target)?;
  }
  Ok((code, starts))
}
