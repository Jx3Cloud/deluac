//! Translate Lua 5.2 and 5.3 instructions into the register operations used by the
//! analysis passes. Serialization, listings and exact comparisons always use
//! the original words and prototype bindings.
use super::{fields, jump_target};
use crate::func::{Function, LuaVersion, UpvalueBinding};
use anyhow::{bail, ensure, Context, Result};
use std::borrow::Cow;
use std::collections::BTreeMap;

// The shared instruction stream uses Lua 5.1 numbering for common operations.
// These additional operations have no single-word Lua 5.1 equivalent.
pub(crate) const GETTABUP: usize = 38;
pub(crate) const SETTABUP: usize = 39;
pub(crate) const LOADKX: usize = 40;

// The prototype-based encodings share the operand formats and control
// flow of Lua 5.2. Translate only the six opcode bits before inspecting
// jumps. The seven additional operations keep distinct codes all the
// way into the instruction graph.
pub(crate) const IDIV: usize = 41;
pub(crate) const SHR: usize = 46;
pub(crate) const BNOT: usize = 47;

pub(crate) fn prototype_opcode(version: LuaVersion, op: usize) -> Option<usize> {
  match (version, op) {
    (LuaVersion::Lua52, 0..=39) | (LuaVersion::Lua53, 0..=15) => Some(op),
    (LuaVersion::Lua53, 16 | 17) => Some(op + 1), // MOD, POW
    (LuaVersion::Lua53, 18) => Some(16),          // DIV
    (LuaVersion::Lua53, 19..=24) => Some(IDIV + op - 19),
    (LuaVersion::Lua53, 25) => Some(19), // UNM
    (LuaVersion::Lua53, 26) => Some(BNOT),
    (LuaVersion::Lua53, 27..=46) => Some(op - 7), // NOT through EXTRAARG
    _ => None,
  }
}

impl Function {
  pub(crate) fn for_lift(&self) -> Result<Cow<'_, Self>> {
    if self.version() == LuaVersion::Lua51 {
      return Ok(Cow::Borrowed(self));
    }
    let mut main = self.clone();
    let environment = main.environment_slot();
    normalize(&mut main, environment)?;
    Ok(Cow::Owned(main))
  }
}

fn abc(op: usize, a: usize, b: usize, c: usize) -> u32 {
  (op | (a << 6) | (c << 14) | (b << 23)) as u32
}

fn jump_forward(skip: u32) -> u32 {
  22 | ((131_071 + skip) << 14)
}

// Lua 5.2 and 5.3 close captured locals on both paths of a repeat test.
// On failure the closing JMP goes back to the loop head. On success
// another closing JMP falls through to the next statement.
fn repeat_closes(words: &[u32], pc: usize, base: usize, target: usize) -> bool {
  base > 0
    && target < pc
    && matches!(words[pc - 1] & 63, 24..=27)
    && matches!(words.get(pc + 1).copied().map(fields), Some((23, level, ..)) if level == base)
    && jump_target(words, pc + 1) == Some(pc + 2)
}

// Every false edge of a compound until can close the same locals and
// jump to the same header. Share the final restart CLOSE so the graph
// keeps a single latch. Distinct headers or close levels stay separate.
#[derive(Default)]
struct RepeatRestart {
  last: usize,
  jumps: Vec<usize>,
}

fn repeat_restarts(words: &[u32]) -> BTreeMap<(usize, usize), RepeatRestart> {
  let mut groups = BTreeMap::new();
  for (pc, &word) in words.iter().enumerate() {
    let (23, level, ..) = fields(word) else {
      continue;
    };
    if let Some(head) = jump_target(words, pc).filter(|&head| repeat_closes(words, pc, level, head))
    {
      groups
        .entry((head, level))
        .or_insert_with(RepeatRestart::default)
        .last = pc;
    }
  }
  groups
}

fn patch_jump(code: &mut [u32], at: usize, target: usize) -> Result<()> {
  let bx = target as i64 - at as i64 - 1 + 131071;
  ensure!((0..=262143).contains(&bx), "expanded jump out of range");
  code[at] |= (bx as u32) << 14;
  Ok(())
}

// Only instructions that start a value in a register can establish
// the base of a local declaration. A call may discard all its results.
fn initializer_base(word: u32) -> Option<usize> {
  match fields(word) {
    (0..=7 | 11..=22 | 37 | 38 | IDIV..=BNOT, dst, ..) => Some(dst),
    (29, dst, _, results, _) if results != 1 => Some(dst),
    _ => None,
  }
}

struct LoopClose {
  // Level of the narrower of two jumps threaded to the loop latch.
  inner_base: usize,
  initialized: Option<usize>,
  captured_above: Option<usize>,
}

// Two jumps can both close the loop body when only an inner branch
// creates the captures. Lua threads the branch close through the body
// close, replacing its level. Recover the first local initialized after
// the guard when the closure has bindings on both sides of that level.
fn nested_loop_close(
  words: &[u32],
  captures: &[Option<usize>; 256],
  start: usize,
  end: usize,
  first: usize,
) -> Option<LoopClose> {
  let closes_body = |pc| {
    matches!(fields(words[pc]), (23, a, ..) if a == first + 1)
      && jump_target(words, pc) == Some(end)
  };
  if !closes_body(end - 2) || !closes_body(end - 1) {
    return None;
  }
  let capture = captures[first..]
    .iter()
    .flatten()
    .copied()
    .filter(|&at| at >= start)
    .min()?;
  let guard = (start + 1..capture)
    .rev()
    .find(|&pc| closes_body(pc) && matches!(words[pc - 1] & 63, 24..=28))?;
  // Only instructions that begin an expression with a register write
  // can establish the inner level. Stores and tests carry other operands.
  let (0..=7 | 11..=22 | 37 | 38 | IDIV..=BNOT, inner, ..) = fields(words[guard + 1]) else {
    return None;
  };
  let captured = |slot: &Option<usize>| slot.is_some_and(|at| at >= start);
  if inner <= first
    || !captures[first..inner].iter().any(captured)
    || !captures[inner..].iter().any(captured)
  {
    return None;
  }
  Some(LoopClose {
    inner_base: inner,
    initialized: None,
    captured_above: Some(capture),
  })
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

// A loop closing its variables and its body can have two JMPs with the
// same close level. Track the first body slot separately, so an earlier
// guard can skip a narrower scope nested inside the loop.
fn loop_closes(f: &Function, words: &[u32]) -> BTreeMap<usize, LoopClose> {
  let mut last_capture = [None; 256];
  let mut closes = BTreeMap::new();
  for (pc, &word) in words.iter().enumerate() {
    let (op, base, _, count, bx) = fields(word);
    let (first_local, latch) = match op {
      37 => {
        record_captures(f, bx, pc, &mut last_capture);
        continue;
      }
      32 => (base + 4, pc),
      34 => (base + 3 + count, pc + 1),
      _ => continue,
    };
    if pc < 2 || first_local >= 256 {
      continue;
    }
    let (23, level, ..) = fields(words[pc - 1]) else {
      continue;
    };
    if let Some(start) = jump_target(words, latch) {
      if level == first_local + 1 {
        if let Some(close) = nested_loop_close(words, &last_capture, start, pc, first_local) {
          closes.insert(pc, close);
        }
        continue;
      }
      if level != base + 4 {
        continue;
      }
      // A guard can run after the binding was initialized but before
      // the closure captures it. Conversely an earlier arm can have
      // used this same slot as a temporary before it became a local.
      let initialized = last_capture[first_local]
        .filter(|&at| at >= start)
        .map(|at| {
          (start..at)
            .rev()
            .find(|&pc| initializer_base(words[pc]) == Some(first_local))
            .unwrap_or(start)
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
          inner_base: first_local,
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
  words: &[u32],
  captures: &[Option<usize>; 256],
  first: usize,
  close: usize,
  outer: usize,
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
    && captures[outer..inner].iter().any(Option::is_some)
    && captures[inner..].iter().flatten().any(|&pc| pc >= first))
  .then_some(inner)
}

fn arm_closes(
  f: &Function,
  words: &[u32],
  loops: &BTreeMap<usize, LoopClose>,
) -> BTreeMap<usize, ArmExit> {
  // The last test that skips an arm identifies its first instruction.
  let mut arms = BTreeMap::new();
  let mut guards = BTreeMap::new();
  let mut nested = BTreeMap::new();
  let mut captures = [None; 256];
  for (pc, &word) in words.iter().enumerate() {
    let (op, level, _, _, bx) = fields(word);
    if op == 37 {
      record_captures(f, bx, pc, &mut captures);
    }
    if op != 23 {
      continue;
    }
    let Some(target) = jump_target(words, pc) else {
      continue;
    };
    if pc > 0 && matches!(words[pc - 1] & 63, 24..=28) {
      if target > pc + 1 {
        arms.insert(target, pc + 1);
        if level != 0 {
          guards
            .entry((level, target))
            .or_insert_with(Vec::new)
            .push(pc + 1);
        }
      }
      continue;
    }
    if level == 0
      || !matches!(words.get(pc+1).copied().map(fields), Some((23,a,..)) if a == level)
      || jump_target(words, pc + 1) != Some(target)
    {
      continue;
    }
    let scope = |&first: &usize| {
      nested_arm_base(words, &captures, first, pc, level - 1).map(|inner| (first, inner))
    };
    // A guard can bypass both closes, even when a third jump skips
    // the else arm. Otherwise the guard can target the else arm itself.
    let ends_scope = target == pc + 2 && !loops.contains_key(&target)
      || target > pc + 3
        && matches!(words.get(pc + 2).copied().map(fields), Some((23, 0, ..)))
        && jump_target(words, pc + 2) == Some(target);
    let inner = if ends_scope {
      guards
        .get(&(level, target))
        .and_then(|starts| starts.iter().rev().find_map(scope))
    } else if target < pc || target > pc + 3 {
      arms.get(&(pc + 2)).and_then(scope)
    } else {
      None
    };
    if let Some(entry) = inner {
      nested.insert(pc, entry);
    }
  }
  let mut exits: BTreeMap<_, Vec<(Option<usize>, usize)>> = BTreeMap::new();
  let mut shared = BTreeMap::new();
  for (pc, &word) in words.iter().enumerate().rev() {
    let (23, base, ..) = fields(word) else {
      continue;
    };
    if base == 0 {
      continue;
    }
    let Some(target) = jump_target(words, pc).filter(|t| *t != pc + 1) else {
      continue;
    };
    let paired = pc > 0 && matches!(words[pc - 1] & 63, 24..=28);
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
      if first.is_some() || paired {
        shared.insert(pc, ArmExit::Jump(close));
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
      Some((23, 0, ..)) if target < pc => {
        // Exits threaded to a while loop's head still pass through the
        // last close immediately before the unconditional back edge.
        active.push((Some(target + 1), pc));
      }
      Some((23, 0, ..)) => {
        // The instruction after the plain jump starts the else arm.
        // Any branch inside the skipped region can share the close,
        // including a plain jump after an assignment or a call.
        active.push((arms.get(&(pc + 2)).copied(), pc));
      }
      Some((23, other, ..)) if base == other && target > pc + 3 => {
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
  words: &[u32],
  pc: usize,
  a: usize,
  target: usize,
  loop_close: Option<&LoopClose>,
  code: &mut Vec<u32>,
  start: &mut Option<usize>,
) -> Result<Option<usize>> {
  let paired = pc > 0 && matches!(words[pc - 1] & 63, 24..=28);
  // Lua may thread a scope's closing jump through the jump at the end
  // of an if arm. The latter is still present in the instruction stream.
  let threaded = words
    .get(pc + 1)
    .is_some_and(|&next| matches!(fields(next), (23, 0, ..)))
    && jump_target(words, pc + 1) == Some(target);
  // Share a final close at the join unless the next instruction is
  // already the jump over an else arm.
  let closes_at = |from: usize| {
    words.get(from).is_some_and(|&next| {
      matches!(fields(next), (23, base, ..) if base == a)
        && jump_target(words, from) == Some(target)
    })
  };
  if target > pc + 1 && closes_at(target - 1) {
    let double = closes_at(target - 2);
    // Adjacent closing jumps can delimit a branch, the loop body and
    // the iterator variables. A guard can bypass the narrower scope
    // when no corresponding upvalue has been captured on its path.
    let standalone = |at: usize| at == 0 || !matches!(words[at - 1] & 63, 24..=28);
    if double && standalone(target - 2) {
      if let Some(scope) = loop_close {
        let nested = target >= 3 && closes_at(target - 3) && standalone(target - 3);
        let inner = target - if nested { 3 } else { 2 };
        if pc >= inner {
          code.push(abc(35, scope.inner_base, 0, 0));
          return Ok(None);
        }
        let entered = scope.captured_above.is_some_and(|at| at < pc)
          || !nested && scope.initialized.is_some_and(|at| at < pc);
        return Ok(Some(if entered { inner } else { inner + 1 }));
      }
      // A conditional can close its own locals immediately before a
      // second jump closes the enclosing block.
      if pc == target - 2 {
        code.push(abc(35, a - 1, 0, 0));
        return Ok(None);
      }
      return Ok(Some(target - 1));
    }
    if paired || !threaded && !double {
      return Ok(Some(target - 1));
    }
  }
  if paired {
    let test = words[pc - 1] & 63;
    if test == 28 {
      // TESTSET copies a register on just one path. Preserve its polarity.
      code.push(jump_forward(1));
    } else {
      // Invert the test to skip over CLOSE and its following JMP.
      *code.last_mut().context("missing jump test")? ^= if test == 27 { 1 << 14 } else { 1 << 6 };
    }
    code.push(jump_forward(2));
    *start = Some(code.len());
  }
  code.push(abc(35, a - 1, 0, 0));
  Ok((paired || (target != pc + 1 && !threaded)).then_some(target))
}

fn normalize(f: &mut Function, environment: Option<usize>) -> Result<()> {
  let mut words = std::mem::take(&mut f.code);
  for (pc, word) in words.iter_mut().enumerate() {
    let op = (*word & 63) as usize;
    let mapped = prototype_opcode(f.version(), op)
      .with_context(|| format!("unexpected Lua {} opcode {op} at {pc}", f.version()))?;
    *word = (*word & !63) | mapped as u32;
  }
  let loops = loop_closes(f, &words);
  let arms = arm_closes(f, &words, &loops);
  let mut repeats = repeat_restarts(&words);
  // Lua 5.3.2 and 5.3.3 distinguish a declared but unused vararg (2)
  // from one read by the function (1). Both need '...' in source.
  // Map them to the Lua 5.1 convention only on the analysis copy.
  f.signature[2] = match (f.version(), f.signature[2]) {
    (_, 0) => 0,
    (_, 1) | (LuaVersion::Lua53, 2) => 2,
    (version, flag) => bail!("invalid Lua {version} vararg flag {flag}"),
  };
  let mut starts = vec![None; words.len() + 1];
  let mut jumps = Vec::new();
  let mut code = Vec::with_capacity(words.len());
  let global = |up: usize, key: usize| -> Option<usize> {
    if Some(up) != environment {
      return None;
    }
    let k = key.checked_sub(256)?;
    let name = f.constants.get(k)?.as_string()?;
    let name = crate::source::identifier(name)?;
    (!matches!(name, "_ENV" | "goto")).then_some(k)
  };
  let mut pc = 0;
  while let Some(&word) = words.get(pc) {
    let (op, a, b, c, bx) = fields(word);
    starts[pc] = Some(code.len());
    let extra = || -> Result<u32> {
      let next = words.get(pc + 1).context("missing EXTRAARG")?;
      ensure!(next & 63 == 39, "expected EXTRAARG at {}", pc + 1);
      Ok(next >> 6)
    };
    match op {
      0 | 1 | IDIV..=BNOT => code.push(word),
      2 => {
        let constant = extra()?;
        code.extend([abc(LOADKX, a, 0, 0), constant]);
        pc += 1;
      }
      4 => {
        ensure!(a + b < 256, "invalid LOADNIL range");
        code.push(abc(3, a, a + b, 0));
      }
      6 => code.push(match global(b, c) {
        Some(name) => abc(5, a, 0, name),
        None => abc(GETTABUP, a, b, c),
      }),
      8 => code.push(match global(a, b) {
        Some(name) if c < 256 => abc(7, c, 0, name),
        _ => abc(SETTABUP, a, b, c),
      }),
      23 | 32 | 33 | 35 => {
        let mut target = jump_target(&words, pc).context("invalid Lua jump")?;
        if op == 23 && target < pc && a > 0 && matches!(words[pc - 1] & 63, 24..=27) {
          if let Some(group) = repeats
            .get_mut(&(target, a))
            .filter(|group| pc <= group.last)
          {
            if !repeat_closes(&words, pc, a, target) {
              group.jumps.push(code.len());
              code.push(abc(22, 0, 0, 0));
              pc += 1;
              continue;
            }
            // True edges reach the first CLOSE, false edges the second.
            let close = abc(35, a - 1, 0, 0);
            code.push(jump_forward(2));
            starts[pc + 1] = Some(code.len());
            code.extend([close, jump_forward(2)]);
            let restart = code.len();
            for at in group.jumps.drain(..) {
              patch_jump(&mut code, at, restart)?;
            }
            code.push(close);
            jumps.push((code.len(), target));
            code.push(abc(22, 0, 0, 0));
            pc += 2;
            continue;
          }
        }
        let (jump, base) = match op {
          23 => {
            let mut level = 0;
            if let Some(&exit) = arms.get(&pc) {
              match exit {
                ArmExit::Jump(close) => target = close,
                ArmExit::Close(base) => {
                  code.push(abc(35, base, 0, 0));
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
              if pc > 0 && words[pc - 1] & 63 == 27 && destination > pc && destination + 1 == target
              {
                level = a;
              }
              target = destination;
            }
            (22, level)
          }
          35 => {
            ensure!(
              pc > 0 && matches!(fields(words[pc-1]), (34, base, ..) if base + 2 == a),
              "unpaired TFORLOOP"
            );
            (22, 0)
          }
          _ => (op - 1, a),
        };
        jumps.push((code.len(), target));
        code.push(abc(jump, base, 0, 0));
      }
      34 => {
        ensure!(
          words.get(pc + 1).is_some_and(|w| w & 63 == 35),
          "unpaired TFORCALL"
        );
        code.push(abc(33, a, 0, c));
      }
      36 => {
        code.push(abc(34, a, b, c));
        if c == 0 {
          code.push(extra()?);
          pc += 1;
        }
      }
      37 => {
        code.push(abc(36, a, b, c));
        let child = f.children.get(bx).context("unknown Lua child prototype")?;
        for binding in child
          .bindings
          .as_deref()
          .context("missing closure bindings")?
        {
          let (op, index) = match *binding {
            UpvalueBinding::Stack(r) if r < f.signature[3] => (0, r),
            UpvalueBinding::Outer(i) if i < f.signature[0] => (4, i),
            _ => bail!("invalid closure binding"),
          };
          code.push(abc(op, 0, usize::from(index), 0));
        }
      }
      3 | 5 | 7 | 9..=22 | 24..=31 | 38 => code.push(word - 1),
      _ => bail!("unexpected prototype opcode {op} at {pc}"),
    }
    pc += 1;
  }
  starts[pc] = Some(code.len());
  for (at, dest) in jumps {
    let target = starts
      .get(dest)
      .copied()
      .flatten()
      .context("jump outside code or into payload")?;
    patch_jump(&mut code, at, target)?;
  }
  // Local lifetimes and line numbers must refer to the expanded code too.
  for (_, start, end) in &mut f.locals {
    for pos in [start, end] {
      if let Some(Some(mapped)) = starts.get(*pos as usize) {
        *pos = *mapped as u64;
      }
    }
  }
  if !f.lines.is_empty() {
    let mut lines = vec![0; code.len()];
    for (pc, start) in starts.iter().take(words.len()).enumerate() {
      if let Some(start) = *start {
        let end = starts[pc + 1..]
          .iter()
          .flatten()
          .next()
          .copied()
          .unwrap_or(code.len());
        lines[start..end].fill(f.lines.get(pc).copied().unwrap_or_default());
      }
    }
    f.lines = lines;
  }
  f.code = code;
  for child in &mut f.children {
    let env = environment.and_then(|slot| {
      child
        .bindings
        .as_ref()?
        .iter()
        .position(|binding| *binding == UpvalueBinding::Outer(slot as u8))
    });
    normalize(child, env)?;
  }
  Ok(())
}
