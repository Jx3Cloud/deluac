use super::{check_with_runner, compare_executable, compile_stripped, run};
use anyhow::{ensure, Context, Result};
use deluac_core::Chunk;
use deluac_decompiler::source::{render_source, solve_roundtrip, OptimizationLevel};
use deluac_vm::Lua;
use std::collections::BTreeSet;

#[path = "repeated_patterns.rs"]
mod repeated;
#[path = "operand_frame_replay.rs"]
mod replay;

const ASSIGNMENT_EXERCISE: &str = include_str!("../corpus/fixtures/assignment_operand_windows.lua");
const BRANCH_EXERCISE: &str = include_str!("../corpus/fixtures/branch_operand_frames.lua");
const REPEATED_EXERCISE: &str = include_str!("../corpus/fixtures/repeated_operand_patterns.lua");

const TAIL_CALL: &str = "return notify(out, slot, key)";
const EARLY_RETURN: &str = "if not active then return out, slot end\nreturn notify(out, slot, key)";
const GUARDED_CALL: &str =
  "if active and key then notify(out, slot, key) end\nreturn out, slot, key";
const CAPTURE_ASSIGNMENT: &str = "return function() return notify(out, slot, key) end";
const CAPTURE_BRANCH: &str = "spare = delta\nreturn function() return emit(spare) end";

type Fixtures = BTreeSet<String>;
type FixtureRunner = fn(&[u8], &str) -> Result<String>;

fn check_bytecode(sample: &str, exercise: &str, run: FixtureRunner) -> Result<()> {
  let lua = Lua::new();
  let original_bytes = lua.load(sample).into_function()?.dump(true);
  let original = Chunk::decode(&original_bytes)?;
  let compile = |source: &[u8]| compile_stripped(&lua, source);
  let mut source = Vec::new();
  render_source(&original, &mut source, OptimizationLevel::Roundtrip)?;
  let plain = compile(&source)?;
  compare_executable(
    &original.main,
    &plain.main,
    &String::from_utf8_lossy(&source),
  );
  let solved = solve_roundtrip(&original, compile)?;
  compare_executable(
    &original.main,
    &solved.compiled.main,
    &String::from_utf8_lossy(&solved.source),
  );
  assert_eq!(
    run(&original_bytes, exercise)?,
    run(&solved.source, exercise)?,
    "solver changed runtime behavior for\n{sample}"
  );
  Ok(())
}

fn check_fixtures(
  name: &str,
  fixtures: Fixtures,
  exercise: &str,
  run: FixtureRunner,
) -> Result<usize> {
  let count = fixtures.len();
  for sample in fixtures {
    check_with_runner(&sample, exercise, &[], run).with_context(|| sample.clone())?;
    check_bytecode(&sample, exercise, run).with_context(|| sample.clone())?;
  }
  println!("{name} checked {count} fixtures with exact bytecode at -O0 and with --solve.");
  Ok(count)
}

fn check_repeated_patterns() -> Result<usize> {
  let mut total = 0;
  for family in repeated::families() {
    let mut fixtures = Fixtures::new();
    for (name, sample) in family.cases {
      ensure!(
        fixtures.insert(sample),
        "duplicate fixture {name} in {}",
        family.name
      );
    }
    total += check_fixtures(family.name, fixtures, REPEATED_EXERCISE, run)?;
  }
  Ok(total)
}

fn assignment_sample(assignment: &str, lower_write: &str, continuation: &str) -> String {
  format!(
    r#"
      function Probe(make, read, input, notify, active, ...)
        local out = make()
        local key, slot = 1, 4
        {assignment}
        {lower_write}
        {continuation}
      end
    "#,
  )
}

fn assignment_fixtures() -> Fixtures {
  let mut fixtures = Fixtures::new();
  for targets in [
    "out[key], key",
    "out.first, out",
    "out.first, slot",
    "slot, out.first",
    "out[key], out[key]",
  ] {
    for rhs in [
      "read(input)",
      "input.first",
      "input.first, ...",
      "input.first, input.preferred or input.fallback",
      "input.first, input.preferred and input.fallback",
      "read(input), input.fallback",
    ] {
      for (lower_write, continuation) in [
        ("", TAIL_CALL),
        ("slot = input.replacement", EARLY_RETURN),
        ("if active then slot = input.replacement end", GUARDED_CALL),
        ("slot = input.replacement", CAPTURE_ASSIGNMENT),
      ] {
        let assignment = format!("{targets} = {rhs}");
        let sample = assignment_sample(&assignment, lower_write, continuation);
        fixtures.insert(sample);
      }
    }
  }

  // These outputs are explicit locals that must survive their stores.
  let assignment = r#"
    local first, second = read(input)
    out.second = second
    out.first = first
  "#;
  for continuation in [
    "return notify(out, first, second)",
    "return function() return notify(out, first, second) end",
  ] {
    let sample = assignment_sample(assignment, "slot = input.replacement", continuation);
    fixtures.insert(sample);
  }

  // Include the previously pinned solver layouts in the same fixture set.
  for (rhs, lower_write, continuation) in [
    ("read(input)", "slot = input.replacement", EARLY_RETURN),
    (
      "input.first",
      "slot = input.replacement",
      "notify(out, slot, key)\nreturn out",
    ),
    (
      "input.first, input.preferred and input.fallback",
      "if active then slot = input.replacement end",
      GUARDED_CALL,
    ),
  ] {
    let sample = assignment_sample(&format!("out[key], key = {rhs}"), lower_write, continuation);
    fixtures.insert(sample);
  }
  for rhs in [
    "read(input), input.fallback",
    "input.first, input.preferred or input.fallback",
  ] {
    for continuation in [
      EARLY_RETURN,
      GUARDED_CALL,
      "out.third, key = read(input)\nreturn out, key",
    ] {
      let sample = assignment_sample(
        &format!("out.first, slot = {rhs}"),
        "slot = input.replacement",
        continuation,
      );
      fixtures.insert(sample);
    }
  }
  fixtures
}

fn branch_sample(declaration: &str, guard: &str, guarded: &str, continuation: &str) -> String {
  format!(
    r#"
      function Probe(state, delta, time, active, emit)
        if active then
          local goal = state.start + delta
          {declaration}
          if {guard} then
            state.speed, state.value = delta / (time * 0.125), state.value + 1
            if goal > 0 then
              {guarded}
            end
            emit(state.value)
          end
          {continuation}
        else
          emit(active)
        end
        return state.value
      end
    "#,
  )
}

fn branch_fixtures() -> Fixtures {
  let mut fixtures = Fixtures::new();
  for declaration in ["local spare = 0", "local spare", "local spare = state.seed"] {
    for guard in ["delta and time", "time and state.ready"] {
      for guarded in [
        "spare = delta\nemit(spare)",
        "state.mark = delta\nspare = state.value\nemit(spare)",
        "spare = delta\nreturn emit(spare)",
        CAPTURE_BRANCH,
      ] {
        for continuation in ["", "return state.value, spare"] {
          let sample = branch_sample(declaration, guard, guarded, continuation);
          fixtures.insert(sample);
        }
      }
    }
  }
  fixtures
}

#[test]
fn generated_operand_frames_check_runtime_and_bytecode() -> Result<()> {
  let mut total = check_fixtures(
    "Assignment operand windows",
    assignment_fixtures(),
    ASSIGNMENT_EXERCISE,
    run,
  )?;
  total += check_fixtures(
    "Branch operand frames",
    branch_fixtures(),
    BRANCH_EXERCISE,
    run,
  )?;
  total += check_fixtures(
    "Operand frame replay",
    replay::fixtures()?,
    replay::EXERCISE,
    replay::run,
  )?;
  total += check_repeated_patterns()?;
  assert_eq!(total, 1_139);
  println!("Combined fixture suite checked {total} fixtures with {total} exact at -O0 and {total} exact with --solve.");
  Ok(())
}

#[test]
fn nil_fields_above_the_constant_operand_limit_stay_in_the_constructor() -> Result<()> {
  // Intern the keys while they fit in RK, then place the nil constant
  // beyond it. Each standalone LOADNIL is an ordinary field value.
  let mut sample = String::from("function Build(post)\npost('lead', {left=1,right=1,tag=1})\n");
  for i in 0..280 {
    sample.push_str(&format!("post('v{i}')\n"));
  }
  sample.push_str("post('record', {left=nil,right=nil,tag='tail'})\nend");
  super::check_without_search(
    &sample,
    r#"
    local count = 0
    Build(function(name, t)
      count = count + 1
      if name == "record" then
        assert(t.tag == "tail" and t.left == nil and t.right == nil)
      end
    end)
    assert(count == 282)
    return tostring(count)
  "#,
  )
}
