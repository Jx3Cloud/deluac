use anyhow::{ensure, Context, Result};
use deluac_core::{Chunk, LuaVersion};
use std::io::Write;
use std::process::{Command, Stdio};

#[test]
#[ignore = "requires the stock Lua compilers for the enabled dialects"]
fn large_constant_pools_and_closure_bindings_preserve_global_names() -> Result<()> {
  use LuaVersion::*;
  let mut source = String::from("local private = {}\n");
  for i in 0..300 {
    source.push_str(&format!("item{i} = 'value{i}'\n"));
  }
  source.push_str(
    "last = imported
     _G.explicit = _G.accessed
     return function(v)
       private.field = private.other
       local env = _G
       env[v] = env[v]
       env = private
       env.not_global = env.also_private
       published = v
       return nested
     end",
  );
  for (version, variable, command) in [
    (Lua51, "LUAC512", "luac5.1.2"),
    (Lua51, "LUAC51", "luac5.1"),
    (Lua52, "LUAC52", "luac5.2"),
    (Lua53, "LUAC53", "luac5.3"),
    (Lua54, "LUAC54", "luac5.4"),
    (Lua55, "LUAC55", "luac5.5"),
  ] {
    if !version.is_enabled() {
      continue;
    }
    for strip in [false, true] {
      let mut compiler = Command::new(std::env::var_os(variable).unwrap_or_else(|| command.into()));
      if strip {
        compiler.arg("-s");
      }
      let mut process = compiler
        .args(["-o", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .with_context(|| format!("start {command}"))?;
      process.stdin.take().unwrap().write_all(source.as_bytes())?;
      let output = process.wait_with_output()?;
      ensure!(output.status.success(), "{command} failed");
      let chunk = Chunk::decode(&output.stdout)?;
      assert_eq!(chunk.version(), version);
      let globals = chunk.globals()?;
      assert_eq!(
        globals.reads,
        [b"imported".as_slice(), b"_G", b"accessed", b"nested"].into(),
        "{command}"
      );
      for i in 0..300 {
        assert!(
          globals.writes.contains(format!("item{i}").as_bytes()),
          "{command} item{i}"
        );
      }
      for name in ["last", "explicit", "published"] {
        assert!(globals.writes.contains(name.as_bytes()), "{command} {name}");
      }
      assert_eq!(globals.writes.len(), 303, "{command}");
      assert_eq!(
        (globals.dynamic_reads, globals.dynamic_writes),
        (1, 1),
        "{command}"
      );
    }
  }
  Ok(())
}
