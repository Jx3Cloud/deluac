use deluac_core::{Chunk, Layout, LuaVersion, Result};
use std::io::Write;
use std::process::{Command, Stdio};

#[test]
#[ignore = "requires the stock Lua compilers for the enabled dialects"]
fn stock_chunks_preserve_bytecode_and_global_names() -> Result<()> {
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
        .unwrap_or_else(|error| panic!("start {command}: {error}"));
      let written = process.stdin.take().unwrap().write_all(source.as_bytes());
      let output = process.wait_with_output()?;
      written?;
      assert!(output.status.success(), "{command} failed");
      let chunk = Chunk::decode(&output.stdout)?;
      assert_eq!(chunk.version(), version);
      assert_eq!(chunk.encode(chunk.layout)?, output.stdout, "{command}");
      let other = Layout {
        little_endian: !chunk.layout.little_endian,
        ..chunk.layout
      };
      let converted = Chunk::convert_layout(&output.stdout, other)?;
      assert_eq!(
        Chunk::convert_layout(&converted, chunk.layout)?,
        output.stdout,
        "{command}"
      );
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
