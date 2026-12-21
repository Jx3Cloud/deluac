//! Run the same stripped and unstripped code with and without API declarations.
use super::checked;
use anyhow::Result;
use std::{ffi::OsStr, fs, path::Path, process::Command};

pub(super) fn check(dir: &Path, compiler: &OsStr, lua: &Path) -> Result<()> {
  let header = dir.join("streams.d.lua");
  fs::write(
    &header,
    r#"
    ---@class Stream
    Stream = {}
    ---@type Stream
    output = nil
    ---@return Stream stream
    function files.open(path) end
    ---@return string line, integer offset
    function Stream:GetEntry() end
    function Stream:Seek(start, count) end
    ---@return string label, integer bytes
    function Stream.describe(prefix) end
  "#,
  )?;
  let program = dir.join("load.lua");
  fs::write(
    &program,
    r#"
    local function move(p, q)
      output:Seek(q, p)
    end
    return function(k)
      local s = files.open(k)
      local a, b = s:GetEntry()
      local c, d = pair()
      local e, f = s.describe("*")
      move(c, d)
      return a, b, c, d, e, f, line
    end
  "#,
  )?;
  let run = |file: &str| {
    checked(Command::new(lua).current_dir(dir).arg("-e").arg(format!(
      r#"
      line = "global"
      output = {{Seek = function(_, x, y) print(x, y) end}}
      files = {{open = function(p) return {{
        GetEntry = function() return p, 42 end,
        describe = function(prefix) return prefix .. p, #p end
      }} end}}
      function pair() return 1, 2 end
      print(dofile("{file}")("input"))
    "#
    )))
  };
  for strip in [false, true] {
    let mut compile = Command::new(compiler);
    if strip {
      compile.arg("-s");
    }
    let input = dir.join("load.luac");
    checked(compile.arg("-o").arg(&input).arg(&program))?;
    let expected = run("load.luac")?;
    for with_header in [false, true] {
      let mut command = Command::new(env!("CARGO_BIN_EXE_deluac"));
      command.args(["-O3", "--comment", "none", "-g", "strict"]);
      if with_header {
        command.arg("--header").arg(&header);
      }
      let text = String::from_utf8(checked(command.arg(&input))?)?;
      if !strip {
        assert!(
          text.contains("move(p, q)") && text.contains("local a, b = s:GetEntry()"),
          "{text}"
        );
      } else if with_header {
        for expected in [
          "(count, start)",
          "function(path)",
          "local stream = files.open(path)",
          "local line_a, offset_a = stream:GetEntry()",
          "local count, start = pair()",
          "local label, bytes = stream.describe(\"*\")",
        ] {
          assert!(text.contains(expected), "missing {expected} in {text}");
        }
      } else {
        assert!(text.contains("local entry_1, entry_2 ="), "{text}");
      }
      fs::write(dir.join("output.lua"), &text)?;
      assert_eq!(run("output.lua")?, expected, "{text}");
    }
  }
  Ok(())
}
