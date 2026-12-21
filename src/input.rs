use crate::args::{Args, Mode, Settings};
use crate::compiler::{self, Compilers};
use anyhow::{ensure, Context, Result};
use deluac_core::{Chunk, LuaVersion};
use std::{
  fs,
  io::{self, Read},
  path::Path,
};

pub fn stdin(path: &Path) -> bool {
  path == Path::new("-")
}

impl Settings {
  pub fn decode(&self, bytes: &[u8]) -> Result<Chunk> {
    let version = LuaVersion::detect(bytes)?;
    ensure!(
      compiler::enabled_versions().any(|v| v == version),
      deluac_core::Error::VersionDisabled(version)
    );
    if let Some(requested) = self.dialect {
      ensure!(
        requested == version,
        "expected Lua {requested}, found Lua {version} bytecode"
      );
    }
    let mut chunk = match self.parse {
      Mode::Strict => Chunk::decode(bytes)?,
      Mode::Permissive => Chunk::decode_prefix(bytes)?.0,
    };
    if self.ignore_debug {
      chunk.strip_debug();
    }
    Ok(chunk)
  }
}

pub fn read(path: &Path) -> Result<Vec<u8>> {
  if stdin(path) {
    let mut bytes = Vec::new();
    io::stdin().lock().read_to_end(&mut bytes)?;
    Ok(bytes)
  } else {
    fs::read(path).with_context(|| path.display().to_string())
  }
}

/// Source compilation never executes the input script.
pub fn chunk(
  bytes: &[u8],
  args: &Args,
  settings: &Settings,
  compilers: &Compilers,
) -> Result<Chunk> {
  if args.source.is_none() {
    let chunk = settings.decode(bytes)?;
    compilers.check_selection(&chunk)?;
    return Ok(chunk);
  }
  let path = args.input();
  let mut source = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
  // Match Lua's file loader for executable scripts and keep subsequent line numbers.
  if source.starts_with(b"#") {
    source = &source[source
      .iter()
      .position(|&b| b == b'\n')
      .unwrap_or(source.len())..];
  }
  ensure!(
    !source.starts_with(b"\x1b"),
    "--source expects Lua text. Pass bytecode as a positional input"
  );
  let compiler = compilers.for_source(settings.dialect)?;
  let mut chunk = compiler
    .compile(source, path)
    .context("compile input source")?;
  if args.strip.unwrap_or(true) || settings.ignore_debug {
    chunk.strip_debug();
  }
  Ok(chunk)
}
