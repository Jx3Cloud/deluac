#![cfg(feature = "lua51")]
//! Exercise the public CLI with chunks compiled from small, self-contained scripts.
use anyhow::{ensure, Result};
use deluac_core::Chunk;
use deluac_vm::Lua;
use serde_json::{json, Value};
use std::{
  fs,
  io::Write,
  process::{Command, Output, Stdio},
};

fn command() -> Command {
  Command::new(env!("CARGO_BIN_EXE_deluac"))
}

fn pipe(args: &[&str], bytes: &[u8]) -> Result<Output> {
  let mut child = command()
    .args(args)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()?;
  child.stdin.take().unwrap().write_all(bytes)?;
  Ok(child.wait_with_output()?)
}

fn text(output: Output) -> Result<String> {
  ensure!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  Ok(String::from_utf8(output.stdout)?)
}

fn source(script: &str, flags: &[&str]) -> Result<String> {
  let mut args = vec!["-D", "lua51", "-s", "-"];
  args.extend(flags);
  text(pipe(&args, script.as_bytes())?)
}

fn compile(script: &str) -> Result<Vec<u8>> {
  Ok(
    Lua::new()
      .load(script)
      .set_name("@example.lua")
      .into_function()?
      .dump(false),
  )
}

const NESTED: &str = r#"local offset = 7
local function outer(amount)
  return function(delta)
    return amount + delta + offset, "inner"
  end
end
return outer, function(n) return n + 1 end"#;

#[test]
fn readable_verification_reports_the_prototype_using_the_block_interpreter() -> Result<()> {
  let mut chunk = Chunk::decode(&compile(NESTED)?)?;
  // More fixed parameters than Lua source can declare. The executable
  // block form can still be recompiled, independently of its readability.
  let child = &mut chunk.main.children[0].children[0];
  child.signature[1] = 201;
  child.signature[3] = 202;
  let bytes = chunk.encode(chunk.layout)?;
  let row = text(pipe(&["--roundtrip", "-O3", "-"], &bytes)?)?;
  let report: Value = serde_json::from_str(&row)?;
  assert_eq!(report["status"], "different");
  assert_eq!(report["block_prototypes"], json!([2]));
  assert_eq!(report["readability"]["layout_retries"], json!([2]));
  assert_eq!(report["readability"]["prototypes"], 4);
  Ok(())
}

#[test]
fn readable_layout_recovers_a_captured_local_before_reusing_its_slot() -> Result<()> {
  // The later call expands the frame well beyond the number of
  // simultaneous locals. Only the first binding escapes through save.
  let script = format!(
    r#"
    local function collect(read, save, finish)
      do
        local first = read(1)
        save(function() return first end)
        first = read(2)
      end
      local second = read(3)
      return finish(second{})
    end
    local saved
    local result = collect(
      function(i) return i end,
      function(f) saved = f end,
      function(x) return x end
    )
    return saved(), result
  "#,
    ", 0".repeat(150),
  );
  let mut chunk = Chunk::decode(&compile(&script)?)?;
  for stripped in [false, true] {
    if stripped {
      chunk.strip_debug();
    }
    let bytes = chunk.encode(chunk.layout)?;
    let code = text(pipe(&["-O3", "--comment", "none", "-"], &bytes)?)?;
    assert!(
      code.contains("do\n    local ") && !code.contains("Cell[1]"),
      "{code}"
    );
    if !stripped {
      assert!(code.contains("local first = read(1)"), "{code}");
      assert!(code.contains("local second = read(3)"), "{code}");
    }
    let lua = Lua::new();
    let expected = lua.load(&bytes).eval::<(i32, i32)>()?;
    assert_eq!(expected, (2, 3));
    assert_eq!(lua.load(&code).eval::<(i32, i32)>()?, expected);
    let row = text(pipe(&["--roundtrip", "-O3", "-"], &bytes)?)?;
    let report: Value = serde_json::from_str(&row)?;
    assert_eq!(report["readability"]["layout_retries"], json!([1]));
    assert_eq!(report["block_prototypes"], json!([]));
  }
  Ok(())
}

#[test]
fn readable_layout_retry_still_renders_a_boolean_field() -> Result<()> {
  let script = r#"
    local function set(t)
      t.enabled = t.flag and true or false
      return t.enabled
    end
    return tostring(set({})), tostring(set({flag = false})), tostring(set({flag = 0}))
  "#;
  let mut chunk = Chunk::decode(&compile(script)?)?;
  for stripped in [false, true] {
    if stripped {
      chunk.strip_debug();
    }
    let bytes = chunk.encode(chunk.layout)?;
    let row = text(pipe(&["--roundtrip", "-O3", "-"], &bytes)?)?;
    let report: Value = serde_json::from_str(&row)?;
    assert_eq!(report["readability"]["layout_retries"], json!([1]));
    let code = text(pipe(&["-O3", "--comment", "none", "-"], &bytes)?)?;
    let t = if stripped { "arg1" } else { "t" };
    assert!(
      code.contains(&format!("{t}.enabled = {t}.flag and true or false")),
      "{code}"
    );
    let lua = Lua::new();
    let expected = lua.load(&bytes).eval::<(String, String, String)>()?;
    assert_eq!(
      lua.load(&code).eval::<(String, String, String)>()?,
      expected
    );
  }
  Ok(())
}

#[test]
fn readable_statistics_cover_the_rendered_tree() -> Result<()> {
  let input = compile(
    r#"
    function test(a, b)
      local x, y = nil, nil
      x, y = a, b
      use(x, y)
      use(x, y)
      if x then return true else return true end
    end
  "#,
  )?;
  let source = text(pipe(&["-O3", "--comment", "none", "-"], &input)?)?;
  let report = text(pipe(
    &["-O3", "--roundtrip", "--comment", "none", "-"],
    &input,
  )?)?;
  let row: Value = serde_json::from_str(&report)?;
  assert_eq!(
    row["readability"],
    json!({
      "prototypes": 2, "layout_retries": [], "layout_required": [],
      "assignments": 2, "parallel_assignments": 1,
      "branches": 0, "discarded_tests": 0, "source_lines": source.lines().count(),
    })
  );
  let exact: Value = serde_json::from_str(&text(pipe(&["--roundtrip", "-"], &input)?)?)?;
  assert_eq!(exact["status"], "identical");
  assert!(exact.get("readability").is_none());
  let dump = text(pipe(
    &[
      "-O3",
      "--dump-pass",
      "readable",
      "--proto-depth",
      "all",
      "-",
    ],
    &input,
  )?)?;
  assert!(
    dump.contains("readable before") && dump.contains("readable after"),
    "{dump}"
  );
  Ok(())
}

#[test]
fn positional_and_input_decompile_by_default_and_disassemble_on_request() -> Result<()> {
  let dir = tempfile::tempdir()?;
  let file = dir.path().join("example.luac");
  let bytes = compile(NESTED)?;
  fs::write(&file, &bytes)?;
  let normal = text(command().arg(&file).output()?)?;
  assert!(
    normal.contains("local offset = 7") && normal.contains("lines=2-6"),
    "{normal}"
  );
  assert!(normal.contains("-- Executable bytecode: identical"));
  assert_eq!(normal, text(pipe(&["-i", "-"], &bytes)?)?);
  assert_eq!(normal, text(pipe(&["-", "-o", "-"], &bytes)?)?);
  let output = dir.path().join("result.lua");
  let result = command()
    .arg("--input")
    .arg(&file)
    .arg("-o")
    .arg(&output)
    .output()?;
  assert!(text(result)?.is_empty());
  assert_eq!(fs::read_to_string(output)?, normal);

  let listing = text(pipe(&["--disassemble", "-"], &bytes)?)?;
  assert!(listing.contains("CLOSURE") && listing.contains("LOADK"));
  let selected = text(pipe(&["--disassemble", "--proto", "2", "-"], &bytes)?)?;
  assert!(selected.contains("function proto#2") && !selected.contains("CLOSURE"));
  let line = text(pipe(&["--line", "3", "-"], &bytes)?)?;
  assert!(line.contains("lines 3..5") && !line.contains("lines 2..6"));
  Ok(())
}

#[test]
fn source_input_compiles_without_running_and_has_explicit_debug_policy() -> Result<()> {
  let code =
    "\u{feff}#!/usr/bin/env lua\nlocal valuable = 41\nerror('must not run')\nreturn valuable + 1";
  let stripped = source(code, &["--list-protos", "--format", "json"])?;
  let stripped: Value = serde_json::from_str(&stripped)?;
  assert_eq!(stripped["source"], Value::Null);
  assert!(stripped["protos"][0]["strings"]
    .as_array()
    .unwrap()
    .contains(&json!("must not run")));
  let debug = source(code, &["--strip", "false", "--comment", "none"])?;
  assert!(debug.contains("valuable"), "{debug}");
  let ignored = source(
    code,
    &["--strip=false", "--ignore-debug", "--comment", "false"],
  )?;
  assert!(!ignored.contains("valuable"));
  assert_eq!(ignored, source(code, &["--strip", "--comment", "none"])?);
  let input = compile("return 1")?;
  assert!(!pipe(&["--source", "-", "-D", "lua5.1"], &input)?
    .status
    .success());
  // This argument error is reported before the CLI reads stdin.
  let missing = command().args(["--source", "-"]).output()?;
  assert!(!missing.status.success());
  assert!(String::from_utf8_lossy(&missing.stderr)
    .contains("--source requires --dialect or --lua-version"));
  let exact = text(pipe(
    &["--source", "-", "--lua-version", "5.1.5"],
    b"return 42",
  )?)?;
  assert!(exact.contains("return 42"));
  Ok(())
}

#[test]
fn json_and_prototype_ids_follow_preorder_and_keep_captures() -> Result<()> {
  let bytes = compile(NESTED)?;
  let listing: Value =
    serde_json::from_slice(&pipe(&["--format", "json", "--list-protos", "-"], &bytes)?.stdout)?;
  assert_eq!(listing["dialect"], "lua5.1");
  assert_eq!(listing["source"], "@example.lua");
  let protos = &listing["protos"];
  assert_eq!(protos[0]["children"], json!([1, 3]));
  assert_eq!(protos[1]["children"], json!([2]));
  assert_eq!(protos[2]["parent"], 1);
  assert_eq!(protos[2]["depth"], 2);
  assert_eq!(protos[2]["strings"], json!(["inner"]));
  assert_eq!(protos[2]["params"], 1);
  assert_eq!(protos[2]["upvalues"], 2);
  assert_eq!(protos[2]["lineStart"], 3);
  let report: Value = serde_json::from_slice(
    &pipe(
      &["--format", "json", "--proto", "2", "--comment", "none", "-"],
      &bytes,
    )?
    .stdout,
  )?;
  assert_eq!(report["kind"], "source");
  assert_eq!(report["protoId"], 2);
  assert_eq!(report["protoCount"], 4);
  assert_eq!(report["failedProtos"], json!([]));
  let selected = report["source"].as_str().unwrap();
  assert!(selected.starts_with("function(delta)"), "{selected}");
  let wrapped = format!("local offset, amount = 7, 30\nlocal f = {selected}\nreturn f(5)");
  let observed: (i64, String) = Lua::new().load(&wrapped).eval()?;
  assert_eq!(observed, (42, "inner".into()));
  assert!(!pipe(&["--proto", "4", "-"], &bytes)?.status.success());
  let hidden: Value = serde_json::from_slice(
    &pipe(
      &["--ignore-debug", "--list-protos", "--format", "json", "-"],
      &bytes,
    )?
    .stdout,
  )?;
  assert_eq!(hidden["source"], Value::Null);
  assert_eq!(hidden["protos"][1]["lineStart"], 0);
  let no_names = source(
    NESTED,
    &["--naming-mode", "debug-like", "--comment", "true"],
  )?;
  for id in 1..=3 {
    assert!(no_names.contains(&format!("proto#{id} ")), "{no_names}");
    assert!(no_names.contains(&format!("p{id}_0")), "{no_names}");
  }
  let simple = source(
    NESTED,
    &["-n", "simple", "--proto", "3", "--comment", "none"],
  )?;
  assert!(simple.starts_with("function(arg1)"));
  let plain = source(
    NESTED,
    &[
      "--proto",
      "3",
      "--preset",
      "exact",
      "--debug-like-include-function",
      "false",
      "--comment",
      "none",
    ],
  )?;
  assert!(plain.starts_with("function(p0)") && !plain.contains("--"));
  Ok(())
}

#[test]
fn parse_modes_keep_validation_and_failed_writes_leave_files_intact() -> Result<()> {
  let bytes = compile("return 42")?;
  let padded = [bytes.as_slice(), b"trailing"].concat();
  assert!(!pipe(&["-p", "strict", "-"], &padded)?.status.success());
  let prefix = text(pipe(&["--parse-mode", "permissive", "-"], &padded)?)?;
  assert_eq!(prefix, text(pipe(&["-"], &bytes)?)?);
  assert!(
    !pipe(&["-p", "permissive", "-"], &bytes[..bytes.len() - 1])?
      .status
      .success()
  );
  let dir = tempfile::tempdir()?;
  let path = dir.path().join("input");
  let dest = dir.path().join("output");
  fs::write(&path, &bytes)?;
  let status = command().arg(&path).arg("-o").arg(&path).output()?;
  assert!(!status.status.success());
  assert_eq!(fs::read(&path)?, bytes);
  fs::write(&dest, b"previous")?;
  fs::write(&path, &padded)?;
  let status = command().arg(&path).arg("--output").arg(&dest).output()?;
  assert!(!status.status.success());
  assert_eq!(fs::read(&dest)?, b"previous");
  assert_eq!(fs::read_dir(dir.path())?.count(), 2);
  Ok(())
}

#[test]
fn pipeline_dumps_respect_stop_stage_depth_and_detail() -> Result<()> {
  let bytes = compile(NESTED)?;
  let output = text(pipe(
    &[
      "--dump",
      "parse,transform,analysis,ast",
      "--stop-after",
      "ast",
      "--proto",
      "1",
      "--proto-depth",
      "all",
      "--detail",
      "verbose",
      "-c",
      "never",
      "--timing",
      "-",
    ],
    &bytes,
  )?)?;
  for part in [
    "Dump Parser",
    "Dump Transformer",
    "Dump Analysis",
    "Dump AST",
    "proto#1",
    "proto#2",
    "origin=",
    "reads=",
    "statements=",
    "pipeline stopped after ast",
    "ast total=",
  ] {
    assert!(output.contains(part), "missing {part} in {output}");
  }
  for part in ["proto#0", "proto#3", "generate total=", "\x1b["] {
    assert!(!output.contains(part), "{output}");
  }
  let root = text(pipe(
    &["--dump", "parser", "--detail", "summary", "-"],
    &bytes,
  )?)?;
  assert!(root.contains("proto#0") && root.contains("proto#1") && !root.contains("proto#2"));
  assert!(!root.contains("CLOSURE"));
  let color = text(pipe(
    &["-d", "--color", "always", "--proto", "2", "-"],
    &bytes,
  )?)?;
  assert!(color.contains("\x1b[") && color.contains("function(delta)"));
  let details = text(pipe(
    &[
      "--dump-pass",
      "normalize,simplify,trim-return",
      "--dump",
      "generate",
      "-t",
      "--format",
      "json",
      "-",
    ],
    &bytes,
  )?)?;
  let json: Value = serde_json::from_str(&details)?;
  let labels: Vec<_> = json["dumps"]
    .as_array()
    .unwrap()
    .iter()
    .map(|dump| dump["label"].as_str().unwrap())
    .collect();
  assert!(labels.contains(&"normalize before") && labels.contains(&"normalize after"));
  assert!(labels.contains(&"simplify before") && labels.contains(&"simplify after"));
  assert_eq!(labels.last(), Some(&"Dump Generate"));
  assert!(json["timingMs"]["generate"].is_number());
  let timed = text(pipe(&["--stop-after", "analysis", "-t", "-"], &bytes)?)?;
  assert!(timed.contains("analysis total=") && !timed.contains("ast total="));
  Ok(())
}

#[test]
fn diagnostic_generation_is_explicit_and_never_reports_success() -> Result<()> {
  let mut chunk = Chunk::decode(&compile("return 42")?)?;
  // Keep the instruction shape valid but point LOADK at a missing constant.
  chunk.main.code[0] = 1 | (123 << 14);
  let malformed = chunk.encode(chunk.layout)?;
  let rejected = pipe(&["-g", "strict", "-"], &malformed)?;
  assert!(!rejected.status.success() && rejected.stdout.is_empty());
  let diagnostic = pipe(
    &["--generate-mode", "permissive", "--format", "json", "-"],
    &malformed,
  )?;
  assert_eq!(diagnostic.status.code(), Some(2), "{:?}", diagnostic);
  let data: Value = serde_json::from_slice(&diagnostic.stdout)?;
  assert_eq!(data["kind"], "diagnostic-pseudocode");
  assert_eq!(data["failedProtos"], json!([0]));
  assert!(data["source"].as_str().unwrap().contains("LOADK"));
  let dir = tempfile::tempdir()?;
  let input = dir.path().join("invalid.luac");
  let existing = dir.path().join("recovered.lua");
  let fresh = dir.path().join("diagnostic.txt");
  fs::write(&input, &malformed)?;
  fs::write(&existing, b"return 42")?;
  for output in [&existing, &fresh] {
    let result = command().arg(&input).arg("-o").arg(output).output()?;
    assert_eq!(result.status.code(), Some(2));
  }
  assert_eq!(fs::read(&existing)?, b"return 42");
  assert!(fs::read_to_string(&fresh)?.contains("LOADK"));
  // The failure is in generation. Earlier stages must be independently usable.
  let parsed = text(pipe(
    &["--stop-after", "parser", "--dump", "parser", "-"],
    &malformed,
  )?)?;
  assert!(parsed.contains("LOADK"));
  Ok(())
}

#[test]
fn formatting_preserves_escaped_bytes_integer_values_and_multibyte_trails() -> Result<()> {
  let code =
    r#"return 255, -42, 1.25, "say \"hello\"", "don't", "\\\"'\000\010", "\214\208", "\129\092""#;
  let original = compile(code)?;
  let expected = Chunk::decode(&original)?;
  for quote in ["prefer-single", "prefer-double", "min-escape"] {
    for encoding in ["utf-8", "gb18030"] {
      let output = pipe(
        &[
          "--input",
          "-",
          "--comment",
          "none",
          "--number-format",
          "hex",
          "--quote-style",
          quote,
          "--string-encoding",
          "gb18030",
          "--output-encoding",
          encoding,
        ],
        &original,
      )?;
      assert!(output.status.success(), "{:?}", output.stderr);
      let regenerated = Lua::new().load(&output.stdout).into_function()?.dump(true);
      let actual = Chunk::decode(&regenerated)?;
      assert!(
        expected.matches_after_resolving_references(&actual),
        "{quote} {encoding}"
      );
      if encoding == "utf-8" {
        let text = String::from_utf8(output.stdout)?;
        assert!(text.contains("0xff, -0x2a, 1.25"), "{text}");
        if quote != "prefer-double" {
          assert!(text.contains(r#"'say "hello"'"#), "{text}");
        }
        if quote != "prefer-single" {
          assert!(text.contains(r#""don't""#), "{text}");
        }
      }
    }
  }
  let raw = source(
    "return '中文'",
    &["--readable-strings", "false", "--comment", "none"],
  )?;
  assert!(raw.contains(r"\228\184\173\230\150\135") && !raw.contains("中文"));
  let readable = source(
    "return '中文'",
    &[
      "--preset",
      "exact",
      "--readable-strings=true",
      "--comment",
      "none",
    ],
  )?;
  assert!(readable.contains("中文"));
  let signed = source(
    "return -0",
    &["--number-format", "hex", "--comment", "none"],
  )?;
  // mlua may convert an integral numeric result to i64. Observe the sign
  // inside Lua and check the exact bits in the recompiled constant pool.
  let bytes = compile(&signed)?;
  let chunk = Chunk::decode(&bytes)?;
  assert!(
    matches!(chunk.main.constants.as_slice(), [deluac_core::Constant::Number(n)] if *n == (-0.0_f64).to_bits())
  );
  let inverse: f64 = Lua::new()
    .load(format!(
      "local function value() {signed} end return 1/value()"
    ))
    .eval()?;
  assert_eq!(inverse, f64::NEG_INFINITY, "{signed}");
  Ok(())
}

#[test]
fn metadata_and_source_resolve_ambiguous_strings_the_same_way() -> Result<()> {
  // The first string is valid under either codec. The second one votes for GB18030.
  let bytes = compile(r#"return "\194\169", "\214\208""#)?;
  let automatic: Value =
    serde_json::from_slice(&pipe(&["--list-protos", "--format", "json", "-"], &bytes)?.stdout)?;
  assert_eq!(automatic["protos"][0]["strings"], json!(["漏", "中"]));
  let utf8: Value = serde_json::from_slice(
    &pipe(
      &[
        "--list-protos",
        "--format",
        "json",
        "--string-encoding",
        "utf8",
        "-",
      ],
      &bytes,
    )?
    .stdout,
  )?;
  assert_eq!(utf8["protos"][0]["strings"][0], "©");
  let rendered = text(pipe(&["-"], &bytes)?)?;
  assert!(rendered.contains("漏") && rendered.contains("中"));
  Ok(())
}

#[test]
fn constructor_layout_overrides_presets_and_preserves_non_list_keys() -> Result<()> {
  let code = "return {a=1,longer=2,q=3}";
  let expanded = source(
    code,
    &[
      "--preset",
      "ai",
      "--comment",
      "none",
      "--indent-width",
      "4",
      "--table-style",
      "expanded",
    ],
  )?;
  assert_eq!(
    expanded,
    "return {\n    a = 1,\n    longer = 2,\n    q = 3\n}\n"
  );
  let compact = source(
    code,
    &[
      "--table-style",
      "compact",
      "--comment",
      "none",
      "--max-line-length",
      "8",
    ],
  )?;
  assert_eq!(compact, "return { a = 1, longer = 2, q = 3 }\n");
  let aligned = source(
    code,
    &[
      "--preset",
      "readable",
      "--table-align-width",
      "12",
      "--comment",
      "none",
    ],
  )?;
  assert!(aligned.contains("a      = 1"), "{aligned}");
  for args in [
    ["--table-align-eq", "false"],
    ["--table-align-eq-max-spaces", "2"],
  ] {
    let unaligned = source(
      code,
      &[
        "--table-style",
        "aligned",
        "--table-align-width",
        "12",
        "--comment",
        "none",
        args[0],
        args[1],
      ],
    )?;
    assert!(unaligned.contains("  a = 1,"), "{unaligned}");
  }
  let safe = "return { [1]=1, [2]=2, [3]=false, [4]='4' }";
  assert!(source(safe, &["--table-drop-index-keys"])?.contains(r#"{ 1, 2, false, "4" }"#));
  let unsafe_keys = "return { [1]=nil, [2]=2 },{[1]=t,[2]=false},{[1]=1,[3]=3}";
  let result = source(unsafe_keys, &["--table-drop-index-keys", "true"])?;
  assert_eq!(result.matches("[1] =").count(), 3);
  let original = source(
    safe,
    &["--preset", "readable", "--table-drop-index-keys", "false"],
  )?;
  assert!(original.contains("[1] = 1"));
  let grid = "return {1,123,4,56,7,89}, {'a','ab','c','d','efg'}";
  let aligned = |cells, width| {
    source(
      grid,
      &[
        "--table-style",
        "aligned",
        "--table-align-width",
        "16",
        "--table-align-cells",
        cells,
        "--table-align-string-width",
        width,
        "--comment",
        "none",
      ],
    )
  };
  let right = aligned("right", "16")?;
  let left = aligned("left", "16")?;
  let auto = aligned("auto", "16")?;
  assert!(right.contains("  1, 123") && left.contains("1  , 123"));
  assert!(
    auto.contains("  1, 123") && auto.contains(r#""a"  , "ab""#),
    "{auto}"
  );
  let no_grid = aligned("auto", "2")?;
  assert!(no_grid.contains("\"a\",\n  \"ab\""), "{no_grid}");
  let wrapped = source(
    "return send(first,second,third)",
    &[
      "--max-line-length",
      "12",
      "--indent-width",
      "3",
      "--comment",
      "none",
    ],
  )?;
  assert!(
    wrapped.contains("send(\n   first,\n   second,"),
    "{wrapped}"
  );
  Ok(())
}

#[test]
fn headers_merge_before_a_single_input_or_directory_is_rendered() -> Result<()> {
  let dir = tempfile::tempdir()?;
  let globals = dir.path().join("globals.d.lua");
  let api = dir.path().join("api.d.lua");
  fs::write(&globals, "---@type Queue\npending = nil")?;
  fs::write(&api, "function Queue:push(message) end")?;
  let input = dir.path().join("in");
  fs::create_dir(&input)?;
  let chunk = compile("return function(x) pending:push(x) end")?;
  for name in ["one.lua", "two.lua"] {
    fs::write(input.join(name), &chunk)?;
  }
  let with_headers = || {
    let mut cmd = command();
    cmd
      .args(["-O3", "--comment", "none", "--ignore-debug", "--header"])
      .arg(&api)
      .arg("--header")
      .arg(&globals);
    cmd
  };
  let file = input.join("one.lua");
  let direct = text(with_headers().arg(&file).output()?)?;
  assert!(direct.contains("pending:push(message)"), "{direct}");
  let proto = text(with_headers().args(["--proto", "1"]).arg(&file).output()?)?;
  assert!(proto.starts_with("function(message)"), "{proto}");
  let output = dir.path().join("out");
  text(
    with_headers()
      .args(["--jobs", "2", "-o"])
      .arg(&output)
      .arg(&input)
      .output()?,
  )?;
  for name in ["one.lua", "two.lua"] {
    assert_eq!(fs::read_to_string(output.join(name))?, direct);
  }
  fs::write(&globals, "---@type Queue\npending = nil\nrun()")?;
  let out = dir.path().join("existing.lua");
  fs::write(&out, "keep")?;
  let error = with_headers().arg("-o").arg(&out).arg(&file).output()?;
  let message = String::from_utf8(error.stderr)?;
  assert!(!error.status.success());
  assert!(
    message.contains("globals.d.lua") && message.contains("header line 3"),
    "{message}"
  );
  assert_eq!(fs::read_to_string(out)?, "keep");
  Ok(())
}

#[test]
fn output_cannot_replace_a_declaration_header() -> Result<()> {
  let dir = tempfile::tempdir()?;
  let root = dir.path();
  fs::create_dir(root.join("sub"))?;
  fs::write(root.join("input.luac"), compile("return read(1)")?)?;
  fs::write(root.join("first.d.lua"), "function read(index) end")?;
  fs::write(root.join("second.d.lua"), "function write(value) end")?;
  #[cfg(unix)]
  std::os::unix::fs::symlink("second.d.lua", root.join("alias.d.lua"))?;
  for (input, dest) in [
    ("input.luac", "first.d.lua"),
    ("-", "sub/../second.d.lua"),
    #[cfg(unix)]
    ("input.luac", "alias.d.lua"),
  ] {
    let before = fs::read(root.join(dest))?;
    let result = command()
      .current_dir(root)
      .args(["-O3", "--header", "first.d.lua", "--header", "second.d.lua"])
      .args(["-o", dest, input])
      .stdin(fs::File::open(root.join("input.luac"))?)
      .output()?;
    assert!(!result.status.success(), "{dest}");
    assert!(String::from_utf8(result.stderr)?.contains("output must differ from header"));
    assert_eq!(fs::read(root.join(dest))?, before);
  }
  Ok(())
}

#[test]
fn readable_argument_names_respect_the_selected_naming_mode() -> Result<()> {
  let script = "function Search(a, b) return string.find(a, b) end";
  let text = source(script, &["-O3", "--comment", "none"])?;
  assert!(text.contains("Search(text, pattern)"), "{text}");
  let unused = "function Select(a, b) return b end";
  assert!(source(unused, &["-O3"])?.contains("Select(_arg1, arg2)"));
  assert!(source(unused, &["-O0"])?.contains("Select(arg1, arg2)"));
  assert!(!source(unused, &["-O3", "-n", "debug-like"])?.contains("_arg1"));
  for flags in [
    &["-O0"][..],
    &["-O3", "-n", "simple"],
    &["-O3", "-n", "debug-like"],
  ] {
    let neutral = source(script, flags)?;
    assert!(!neutral.contains("pattern"), "{neutral}");
  }
  Ok(())
}

#[test]
fn readable_methods_require_receiver_evidence_and_heuristic_names() -> Result<()> {
  let script = r#"
    local t = {}
    function t:detail() return self.n end
    function t:lookup() return self:detail() end
    function t.load(opts) return opts.n end
    return t
  "#;
  let code = source(script, &["-O3", "--comment", "none"])?;
  assert!(code.contains("function exports:detail()"), "{code}");
  assert!(code.contains("function exports:lookup()"), "{code}");
  assert!(code.contains("function exports.load("), "{code}");
  for flags in [
    &["-O0"][..],
    &["-O3", "-n", "simple"],
    &["-O3", "-n", "debug-like"],
  ] {
    let code = source(script, flags)?;
    assert!(
      !code.contains(":lookup(") && !code.contains("self"),
      "{code}"
    );
  }
  Ok(())
}

#[test]
fn readable_exports_use_heuristic_names_only_for_stripped_modules() -> Result<()> {
  let script = r#"
    local original = {}
    function original.open(input)
      return input.id
    end
    function original.close(handle)
      original.last = handle
    end
    return original
  "#;
  let readable = source(script, &["-O3", "--comment", "none"])?;
  assert!(readable.starts_with("local exports = {}"), "{readable}");
  assert!(readable.contains("function exports.open("), "{readable}");
  assert!(readable.contains("exports.last = "), "{readable}");
  assert!(
    readable.trim_end().ends_with("return exports"),
    "{readable}"
  );

  let named = text(pipe(&["-O3", "--comment", "none", "-"], &compile(script)?)?)?;
  assert!(named.contains("function original.open(input)"), "{named}");
  for flags in [
    &["-O0"][..],
    &["-O3", "-n", "simple"],
    &["-O3", "-n", "debug-like"],
  ] {
    let neutral = source(script, flags)?;
    assert!(!neutral.contains("exports"), "{neutral}");
  }
  let array = source("local a = {} a[1] = function() end return a", &["-O3"])?;
  assert!(!array.contains("exports"), "{array}");
  Ok(())
}

#[test]
fn readable_layout_accounts_for_prefixes_and_keeps_executable_code() -> Result<()> {
  let script = r#"
    function Build(alpha, beta, gamma, delta, first, last)
      local request = create(alpha, beta, gamma, delta)
      inspect(request)
      return first, request, last, finish(alpha, beta, gamma, delta)
    end
    function Coordinates(point)
      local horizontal, vertical = point.horizontal, point.vertical
      return horizontal, vertical
    end
  "#;
  let input = compile(script)?;
  let formatted = |width: &str, indent: &str| {
    text(pipe(
      &[
        "-O3",
        "--comment",
        "none",
        "--max-line-length",
        width,
        "--indent-width",
        indent,
        "-",
      ],
      &input,
    )?)
  };
  let wide = formatted("200", "3")?;
  let narrow = formatted("42", "3")?;
  let flat = formatted("42", "0")?;
  assert!(
    wide.contains("local request = create(alpha, beta, gamma, delta)"),
    "{wide}"
  );
  assert!(
    wide.contains("local horizontal, vertical = point.horizontal, point.vertical"),
    "{wide}"
  );
  assert!(
    narrow.contains("local horizontal = point.horizontal"),
    "{narrow}"
  );
  assert!(
    narrow.contains("local vertical = point.vertical"),
    "{narrow}"
  );
  assert!(narrow.contains("function Build(\n   "), "{narrow}");
  assert!(
    narrow.contains("local request = create(\n      "),
    "{narrow}"
  );
  assert!(
    narrow
      .lines()
      .all(|l| l.chars().count() <= 42 && l.trim_end() == l),
    "{narrow}"
  );
  assert!(flat.lines().all(|l| l.trim_start() == l), "{flat}");
  let original = Chunk::decode(&compile(&wide)?)?;
  let stripped = source(
    script,
    &["-O3", "--comment", "none", "--max-line-length", "42"],
  )?;
  assert!(stripped.contains("function Build(\n  arg1"), "{stripped}");
  assert!(
    stripped.lines().all(|l| l.chars().count() <= 42),
    "{stripped}"
  );
  for text in [narrow, flat, formatted("1", "2")?, stripped] {
    let recompiled = Chunk::decode(&compile(&text)?)?;
    assert_eq!(
      original.prototypes().count(),
      recompiled.prototypes().count()
    );
    for (a, b) in original.prototypes().zip(recompiled.prototypes()) {
      assert!(a.function.same_prototype_code(b.function), "{text}");
    }
  }
  let call = "return submit(config.settings.position.start.line, config.settings.position.start.column, config.settings.position.end_line)";
  for options in [&["-O0"][..], &["--preset", "readable"]] {
    assert!(source(call, options)?.contains(call));
  }
  let wrapped = source(call, &["-O3"])?;
  assert!(wrapped.contains("return submit(\n  "), "{wrapped}");
  let single = "function Check(item) return lookup(item.language, item.position.line, item.position.column, item.message) end";
  assert_eq!(
    text(pipe(&["-O3", "--comment", "none", "-"], &compile(single)?)?)?.trim(),
    single
  );
  Ok(())
}

#[test]
fn readable_folds_respect_the_optimization_level_and_return_budget() -> Result<()> {
  let script = "function Less(a, b) if a < b then return true else return false end end";
  let normal = source(script, &["-O0", "--comment", "none"])?;
  assert!(
    normal.contains("return true") && normal.contains("return false"),
    "{normal}"
  );
  assert_eq!(
    source(script, &["--preset", "readable", "--comment", "none"])?,
    normal
  );
  let folded = source(script, &["-O3", "--comment", "none"])?;
  assert!(folded.contains("return arg1 < arg2"), "{folded}");
  assert_eq!(
    source(
      script,
      &[
        "-O3",
        "--comment",
        "none",
        "--return-inline-max-complexity",
        "0"
      ]
    )?,
    normal
  );
  Ok(())
}

#[test]
fn returning_a_short_circuit_respects_the_combined_cost() -> Result<()> {
  let script = "function Probe(read, alt) local x = read() return x or alt end";
  let render = |limit| {
    source(
      script,
      &[
        "-O3",
        "--comment",
        "none",
        "--return-inline-max-complexity",
        limit,
      ],
    )
  };
  let kept = render("1")?;
  let direct = render("2")?;
  assert!(
    kept.contains("local ") && !kept.contains("return arg1() or"),
    "{kept}"
  );
  assert!(direct.contains("return arg1() or arg2"), "{direct}");
  Ok(())
}

#[test]
fn returning_a_local_in_place_respects_the_return_budget() -> Result<()> {
  let script = r#"function Choose(t, read, make)
    t.store = make()
    local a = t.value
    local n = 1
    local result = "left " .. read(a)
    return result
  end"#;
  let render = |limit| {
    source(
      script,
      &[
        "-O3",
        "--comment",
        "none",
        "--return-inline-max-complexity",
        limit,
      ],
    )
  };
  let kept = render("0")?;
  let direct = render("2")?;
  assert!(kept.contains(" = \"left \" .."), "{kept}");
  assert!(direct.contains("return \"left \" .."), "{direct}");
  Ok(())
}

#[test]
fn forwarding_a_branch_result_respects_the_return_budget() -> Result<()> {
  let script = "local x = 42\nif active then x = read() end\nreturn x";
  let render = |limit: &str| {
    source(
      script,
      &[
        "-O3",
        "--comment",
        "none",
        "--return-inline-max-complexity",
        limit,
      ],
    )
  };
  let direct = render("1")?;
  let kept = render("0")?;
  assert!(
    direct.contains("return (read())") && direct.contains("return 42"),
    "{direct}"
  );
  assert!(
    kept.contains("local ") && !kept.contains("return (read())"),
    "{kept}"
  );
  for code in [direct, kept] {
    let lua = Lua::new();
    lua.load("function read() return false, 7 end").exec()?;
    assert_eq!(lua.load(&code).eval::<i64>()?, 42);
    lua.globals().set("active", true)?;
    assert_eq!(
      lua.load(&code).eval::<(bool, Option<i64>)>()?,
      (false, None)
    );
  }
  Ok(())
}

#[test]
fn a_literal_selection_counts_both_logical_operators() -> Result<()> {
  let script = "function Rank(flag) if flag then return 0 else return 1 end end";
  let render = |limit| {
    source(
      script,
      &[
        "-O3",
        "--comment",
        "none",
        "--return-inline-max-complexity",
        limit,
      ],
    )
  };
  let folded = render("2")?;
  let split = render("1")?;
  assert!(folded.contains("return arg1 and 0 or 1"), "{folded}");
  assert!(
    split.contains("return 0") && split.contains("return 1"),
    "{split}"
  );
  Ok(())
}

#[test]
fn inline_limits_keep_temporaries_without_duplicating_side_effects() -> Result<()> {
  for (script, flag, expression) in [
    ("return f(x+y)", "--args-inline-max-complexity", "f(x + y)"),
    ("return a[b+c]", "--index-inline-max-complexity", "a[b + c]"),
    (
      "return get().field",
      "--access-base-inline-max-complexity",
      "get().field",
    ),
    (
      "return get().field",
      "--return-inline-max-complexity",
      "return get().field",
    ),
  ] {
    let inline = source(script, &["--comment", "none", flag, "100"])?;
    assert!(inline.contains(expression), "{inline}");
    let kept = source(script, &["--comment", "none", flag, "0"])?;
    assert!(
      !kept.contains(expression) && kept.contains("local "),
      "{flag}\n{kept}"
    );
    let lua = Lua::new();
    lua.load("x,y,b,c = 20,22,1,2\na={[3]=42}\ncalls=0\nfunction get() calls=calls+1 return {field=42} end\nfunction f(v) return v, v+1 end").exec()?;
    let result: (i64, Option<i64>) = lua.load(&kept).eval()?;
    assert_eq!(result, (42, script.contains("f(").then_some(43)));
    assert_eq!(
      lua.globals().get::<_, i64>("calls")?,
      i64::from(script.contains("get()"))
    );
  }
  Ok(())
}

#[test]
fn readable_returns_respect_limits_on_nested_operands() -> Result<()> {
  for (initializer, operand, flag, combined) in [
    (
      "read()",
      "use(x)",
      "--args-inline-max-complexity",
      "return use((read()))",
    ),
    (
      "t.read",
      "t[x]",
      "--index-inline-max-complexity",
      "return t[t.read]",
    ),
    (
      "read(t)",
      "x.key",
      "--access-base-inline-max-complexity",
      "return read(t).key",
    ),
    (
      "t.read",
      "x:run()",
      "--access-base-inline-max-complexity",
      "return t.read:run()",
    ),
    (
      "read(t)",
      "x.key",
      "--return-inline-max-complexity",
      "return read(t).key",
    ),
  ] {
    let declaration = format!("local x = {initializer}");
    let bytes = compile(&format!(
      "function Lookup(t, read, use) {declaration} return {operand} end"
    ))?;
    let render = |n| text(pipe(&["-O3", "--comment", "none", flag, n, "-"], &bytes)?);
    let compact = render("8")?;
    let separate = render("0")?;
    assert!(compact.contains(combined), "{flag}\n{compact}");
    assert!(
      separate.contains(&declaration) && separate.contains(operand),
      "{flag}\n{separate}"
    );
  }
  Ok(())
}

#[test]
fn larger_inline_limits_preserve_observable_call_frames() -> Result<()> {
  // A zero-argument call can leave a temporary in the slot a lookup
  // would reuse. A metamethod can observe it through a weak table.
  for (operand, flag) in [
    ("t[x]", "--index-inline-max-complexity"),
    ("x.key", "--access-base-inline-max-complexity"),
    ("x:run()", "--access-base-inline-max-complexity"),
    ("x.key", "--return-inline-max-complexity"),
  ] {
    let bytes = compile(&format!(
      "function Lookup(t, read) local x = read() return {operand} end"
    ))?;
    let source = text(pipe(&["-O3", "--comment", "none", flag, "8", "-"], &bytes)?)?;
    assert!(
      source.contains("local x = read()") && source.contains(&format!("return {operand}")),
      "{flag}\n{source}"
    );
  }
  Ok(())
}

#[test]
fn readable_branches_honor_argument_and_return_limits() -> Result<()> {
  let bytes = compile(
    r#"function Send(flag, send)
      if flag then return send("yes") else return send("no") end
    end"#,
  )?;
  for flag in [
    "--args-inline-max-complexity",
    "--return-inline-max-complexity",
  ] {
    let render = |n| text(pipe(&["-O3", "--comment", "none", flag, n, "-"], &bytes)?);
    let compact = render("4")?;
    let separate = render("0")?;
    assert!(
      compact.contains(r#"return send(flag and "yes" or "no")"#),
      "{flag}\n{compact}"
    );
    assert!(separate.contains("if flag then"), "{flag}\n{separate}");
    assert_eq!(separate.matches("return send(").count(), 2);
  }
  Ok(())
}

#[test]
fn readable_initializers_respect_operand_limits() -> Result<()> {
  for (initializer, update, flag, combined) in [
    (
      "not read()",
      "apply(x)",
      "--args-inline-max-complexity",
      "apply(not read())",
    ),
    (
      "read()",
      "t[x]",
      "--index-inline-max-complexity",
      "t[read()]",
    ),
    (
      "read()",
      "x.field",
      "--access-base-inline-max-complexity",
      "read().field",
    ),
  ] {
    let bytes = compile(&format!(
      "function Update(read, apply, t) local x = {initializer} x = {update} return x,x end"
    ))?;
    let render = |n| text(pipe(&["-O3", "--comment", "none", flag, n, "-"], &bytes)?);
    let compact = render("4")?;
    let separate = render("0")?;
    assert!(
      compact.contains(&format!("local x = {combined}")),
      "{flag}\n{compact}"
    );
    assert!(
      separate.contains(&format!("local x = {initializer}")) && separate.contains(update),
      "{flag}\n{separate}"
    );
  }
  Ok(())
}

#[test]
fn verification_reports_stdin_and_compiled_source_distinctly() -> Result<()> {
  let bytes = compile("return 40 + 2")?;
  let report = text(pipe(
    &[
      "-i",
      "-",
      "--roundtrip",
      "--solve",
      "--require-identical",
      "--compare-ir",
      "--number-format",
      "hex",
    ],
    &bytes,
  )?)?;
  let row: Value = serde_json::from_str(&report)?;
  assert_eq!(row["path"], "stdin.luac");
  assert_eq!(row["status"], "identical");
  assert_eq!(row["binary_identical"], true);
  assert_eq!(row["ir"]["resolved_match"], true);
  assert!(row["solver"]["attempts"].is_number());
  let report = source("return 42", &["--roundtrip", "--require-identical"])?;
  let row: Value = serde_json::from_str(&report)?;
  assert_eq!(row["binary_identical"], Value::Null);
  assert_eq!(row["status"], "identical");
  let dir = tempfile::tempdir()?;
  let invalid = dir.path().join("broken");
  fs::write(&invalid, &bytes[..9])?;
  let report = dir.path().join("report.jsonl");
  let status = command()
    .arg(&invalid)
    .arg("--roundtrip")
    .arg("-o")
    .arg(&report)
    .output()?;
  assert!(!status.status.success());
  let error: Value = serde_json::from_slice(&fs::read(report)?)?;
  assert_eq!(error["status"], "error");
  Ok(())
}

#[test]
fn parallel_tree_jobs_match_single_worker_output_and_roll_back_errors() -> Result<()> {
  let dir = tempfile::tempdir()?;
  let input = dir.path().join("input");
  fs::create_dir_all(input.join("sub"))?;
  let nested = compile(NESTED)?;
  for file in ["one", "two", "sub/three", "sub/four"] {
    fs::write(input.join(file), &nested)?;
  }
  fs::write(input.join("sub/plain.lua"), b"return 'source'")?;
  let run = |jobs: &str, name: &str| {
    command()
      .arg(&input)
      .args(["-j", jobs, "--format", "json", "--comment", "none", "-o"])
      .arg(dir.path().join(name))
      .output()
  };
  for (jobs, dir_name) in [("1", "serial"), ("3", "parallel")] {
    let summary: Value = serde_json::from_str(&text(run(jobs, dir_name)?)?)?;
    assert_eq!(
      summary,
      json!({"total":5,"succeeded":4,"copied":1,"failed":0})
    );
    assert_eq!(
      fs::read(dir.path().join(dir_name).join("sub/plain.lua"))?,
      b"return 'source'"
    );
  }
  for file in ["one", "two", "sub/three", "sub/four"] {
    let single = fs::read(dir.path().join("serial").join(file))?;
    assert!(single.starts_with(b"local offset"));
    assert_eq!(single, fs::read(dir.path().join("parallel").join(file))?);
  }
  let report = dir.path().join("results.jsonl");
  let verify = |out: &std::path::Path| {
    command()
      .arg("--roundtrip")
      .arg(&input)
      .arg("-o")
      .arg(out)
      .output()
  };
  assert!(text(verify(&report)?)?.is_empty());
  assert_eq!(fs::read_to_string(report)?.lines().count(), 4);
  let inside = input.join("results.jsonl");
  assert!(!verify(&inside)?.status.success() && !inside.exists());
  fs::write(input.join("sub/broken"), &nested[..11])?;
  assert!(!run("4", "incomplete")?.status.success());
  assert!(!dir.path().join("incomplete").exists());
  Ok(())
}

#[test]
fn contradictory_modes_and_unsupported_dialects_are_rejected() -> Result<()> {
  for args in [
    &["--input", "-", "other"][..],
    &["--source", "-", "-D", "lua51", "--input", "-"],
    &["--dump", "ast", "--stop-after", "parser", "-"],
    &["--dump-pass", "simplify", "--stop-after", "analysis", "-"],
    &["--roundtrip", "--ignore-debug", "-"],
    &["--roundtrip", "--parse-mode", "permissive", "-"],
    &["--proto-depth", "1", "-"],
    &["--proto", "1", "--list-protos", "-"],
    &["--disassemble", "--roundtrip", "-"],
    &["--debug", "--roundtrip", "-"],
    &["-D", "luajit", "-"],
    &["-D", "luau", "-"],
    &["--strip", "false", "-"],
    &["-j", "2", "-"],
    &["-j", "0", "-"],
    &["--indent-width", "65", "-"],
    &["--format", "json", "--output-encoding", "gb18030", "-"],
  ] {
    let output = command().args(args).stdin(Stdio::null()).output()?;
    assert!(
      !output.status.success() && !output.stderr.is_empty(),
      "{args:?}"
    );
  }
  #[cfg(feature = "lua52")]
  {
    let rejected = pipe(&["-D", "lua52", "-"], &compile("return 42")?)?;
    assert!(
      !rejected.status.success()
        && String::from_utf8(rejected.stderr)?.contains("expected Lua 5.2")
    );
  }
  Ok(())
}

#[test]
#[ignore = "requires luac5.1.2 and luac5.1 on PATH"]
fn short_circuit_returns_follow_the_compiled_jump() -> Result<()> {
  // The early compiler can wire the failed test straight to RETURN.
  // The later compiler loads the literal on that edge instead.
  let program = br#"
    local function identity(x)
      if x then return x else return true or x end
    end
    local function conjunction(x, y)
      if x then return y else return false and y end
    end
    local function field_guard(t, y)
      if t.x then return y else return true or y end
    end
    local function report_if_set(src, yes, report)
      if not not src.x or yes then report(yes) return yes else return true or report(yes) end
    end
    local function literal(src, yes, report)
      local seen = src.x
      if yes or false then return seen else return true or report(yes) end
    end
    local count = 0
    local src = setmetatable({}, {__index = function() count = count + 1 return "field" end})
    local function report() count = count + 10 end
    assert(report_if_set(src, false, report) == false and count == 11)
    assert(literal(src, nil, report) == true and count == 12)
    local function mixed(t, x, report)
      if (t.x or x) and false then return 0 else return false and report(x) end
    end
    local function always(t, yes, report)
      if (yes and t.x) or true then return yes else return true or report(yes) end
    end
    local function nil_test(x)
      if nil and true then return x else return true or x end
    end
    local function explicit_nil(x)
      x = x + 1
      if nil and true then return x else return true or x end
    end
    assert(nil_test(0) == explicit_nil(0))
    local selected = mixed(src, nil, report)
    assert(always(src, true, report) == true and count == 14)
    local function check(x)
      return tostring(identity(x)) .. "," .. tostring(conjunction(x, 19)) .. "," .. tostring(field_guard({ x = x }, 19))
    end
    return check(nil), check(false), check(37), tostring(selected) .. "," .. tostring(nil_test(0))
  "#;
  for (version, compiler, nil, falsy, selected) in [
    (
      "5.1.2",
      "luac5.1.2",
      "nil,nil,nil",
      "false,false,false",
      "field,nil",
    ),
    (
      "5.1.5",
      "luac5.1",
      "true,false,true",
      "true,false,true",
      "false,true",
    ),
  ] {
    for strip in ["true", "false"] {
      let mut flags = vec![
        "--lua-version",
        version,
        "--luac",
        compiler,
        "-s",
        "-",
        "--strip",
        strip,
      ];
      let mut verify = flags.clone();
      verify.extend(["--roundtrip", "--require-identical"]);
      let report: Value = serde_json::from_str(&text(pipe(&verify, program)?)?)?;
      assert_eq!(report["status"], "identical");
      flags.extend(["-O3", "--comment", "none"]);
      let code = text(pipe(&flags, program)?)?;
      if strip == "false" {
        let expected = if version == "5.1.2" {
          "return x and y"
        } else {
          "return x or true"
        };
        assert!(code.contains(expected), "{version}\n{code}");
        let result = if version == "5.1.2" { "nil" } else { "true" };
        assert!(
          code
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .contains(&format!("function nil_test(x) return {result} end")),
          "{version}\n{code}"
        );
      }
      let output = Lua::new()
        .load(&code)
        .eval::<(String, String, String, String)>()?;
      assert_eq!(
        output,
        (nil.into(), falsy.into(), "37,19,19".into(), selected.into()),
        "{version}\n{code}"
      );
    }
  }
  Ok(())
}

#[test]
#[ignore = "requires luac5.1.2 on PATH"]
fn readable_boolean_conversions_survive_early_lua51_jumps() -> Result<()> {
  let program = br#"
    local function either(a, b)
      return not not (a or b)
    end
    local function convert(a, b)
      return not not a, not not (a or b), not not a and b
    end
    local function check(a, b)
      local x, y, z = convert(a, b)
      assert(x == (not not a) and y == (not not (a or b)))
      assert(either(a, b) == y)
      if a then assert(z == b) else assert(z == false) end
    end
    check(nil, 1)
    check(nil, false)
    check(false, 2)
    check(0, nil)
    check("", "value")
    return true
  "#;
  // Compiling the readable source with the embedded VM alone would
  // miss the TESTSET jump threading of the older compiler.
  let dir = tempfile::tempdir()?;
  let source = dir.path().join("readable.lua");
  for strip in ["true", "false"] {
    let code = text(pipe(
      &[
        "-O3",
        "--comment",
        "none",
        "--lua-version",
        "5.1.2",
        "--luac",
        "luac5.1.2",
        "-s",
        "-",
        "--strip",
        strip,
      ],
      program,
    )?)?;
    assert!(code.contains(" and true or false"), "{code}");
    assert!(code.contains("return false"), "{code}");
    fs::write(&source, &code)?;
    let compiled = Command::new("luac5.1.2")
      .args(["-o", "-"])
      .arg(&source)
      .output()?;
    ensure!(
      compiled.status.success(),
      "{}",
      String::from_utf8_lossy(&compiled.stderr)
    );
    assert!(Lua::new().load(&compiled.stdout).eval::<bool>()?, "{code}");
  }
  Ok(())
}

#[test]
#[ignore = "requires luac5.1.2 on PATH"]
fn threaded_true_jump_cannot_return_the_tested_nil() -> Result<()> {
  // A NOT around the complete expression would compile to TESTSET here.
  let program = br#"
    local function update(value, probe)
      local result = probe(1)
      result = ((not value or false) and true) or probe(2)
      return result
    end
    local function probe(n) return n end
    return tostring(update(nil, probe)), tostring(update(false, probe)), update(0, probe)
  "#;
  for strip in ["true", "false"] {
    let mut flags = vec![
      "--lua-version",
      "5.1.2",
      "--luac",
      "luac5.1.2",
      "-s",
      "-",
      "--strip",
      strip,
    ];
    let mut verify = flags.clone();
    verify.extend(["--roundtrip", "--require-identical"]);
    let report: Value = serde_json::from_str(&text(pipe(&verify, program)?)?)?;
    assert_eq!(report["status"], "identical");
    flags.extend(["-O3", "--comment", "none"]);
    let code = text(pipe(&flags, program)?)?;
    let result = Lua::new().load(&code).eval::<(String, String, i32)>()?;
    assert_eq!(result, ("true".into(), "true".into(), 2), "{code}");
  }
  Ok(())
}

#[test]
#[ignore = "requires luac5.1.2 and luac5.1 on PATH"]
fn both_stock_51_compilers_strip_debug_like_the_cli() -> Result<()> {
  let dir = tempfile::tempdir()?;
  let input = dir.path().join("example.lua");
  let output = dir.path().join("stripped.luac");
  fs::write(&input, NESTED)?;
  for (release, compiler) in [("5.1.2", "luac5.1.2"), ("5.1.5", "luac5.1")] {
    let build = |strip: bool| -> Result<Vec<u8>> {
      let mut c = Command::new(compiler);
      if strip {
        c.arg("-s");
      }
      let result = c.arg("-o").arg(&output).arg(&input).output()?;
      ensure!(result.status.success(), "{compiler} failed");
      Ok(fs::read(&output)?)
    };
    let mut chunk = Chunk::decode(&build(false)?)?;
    chunk.strip_debug();
    let expected = build(true)?;
    assert_eq!(chunk.encode(chunk.layout)?, expected);
    let via_source = text(
      command()
        .args([
          "--lua-version",
          release,
          "--luac",
          compiler,
          "--comment",
          "none",
          "-s",
        ])
        .arg(&input)
        .output()?,
    )?;
    let via_bytecode = text(pipe(&["--comment", "none", "-"], &expected)?)?;
    assert_eq!(via_source, via_bytecode);
  }
  Ok(())
}

#[test]
fn focused_function_keeps_its_own_setlist_helper() -> Result<()> {
  // A SETLIST into an existing table cannot be folded into a constructor.
  let mut chunk = Chunk::decode(&compile("return function(t) return t end")?)?;
  chunk.strip_debug();
  let child = &mut chunk.main.children[0];
  child.constants = vec![deluac_core::Constant::Number(42.0f64.to_bits())];
  child.code = vec![
    1 | (1 << 6),               // LOADK R1 K0
    34 | (1 << 23) | (1 << 14), // SETLIST R0 1 1
    30 | (2 << 23),             // RETURN R0 2
    30 | (1 << 23),             // RETURN R0 1
  ];
  let bytes = chunk.encode(chunk.layout)?;
  let fragment = text(pipe(
    &["--proto", "1", "--comment", "none", "-g", "strict", "-"],
    &bytes,
  )?)?;
  assert!(fragment.contains("__lua_setlist"), "{fragment}");
  let wrapped = format!("local f = {fragment}\nlocal t = {{}}\nassert(f(t) == t)\nreturn t[1]");
  assert_eq!(Lua::new().load(&wrapped).eval::<i64>()?, 42);
  Ok(())
}
