//! Select a verification compiler independently of bytecode decoding.
//! An explicit release must match the banner. Automatic selection follows
//! each input header and probes a default program at most once per run.
use anyhow::{ensure, Context, Result};
use clap::{builder::PossibleValue, ValueEnum};
use deluac_core::{Chunk, Function, LuaVersion};
use deluac_decompiler::source::{solve_roundtrip_with_options, SolvedSource, SourceOptions};
use deluac_decompiler::SolveError;
#[cfg(feature = "lua51")]
use deluac_vm::{Compiler as BundledCompiler, BUNDLED_COMPILER};
use std::{
  cell::OnceCell,
  fs, io,
  path::{Path, PathBuf},
  process::{Command, Stdio},
};

#[derive(Clone, Copy, Debug)]
enum Program {
  #[cfg(feature = "lua51")]
  Bundled,
  // A build with no dialects has no registered programs.
  #[cfg_attr(
    not(any(
      feature = "lua51",
      feature = "lua52",
      feature = "lua53",
      feature = "lua54",
      feature = "lua55"
    )),
    allow(dead_code)
  )]
  External(&'static str),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct CompilerVersion {
  release: &'static str,
  program: Program,
  default_for: Option<LuaVersion>,
}

const RELEASES: &[CompilerVersion] = &[
  #[cfg(feature = "lua51")]
  CompilerVersion {
    release: "5.1.2",
    program: Program::External("luac5.1.2"),
    default_for: None,
  },
  #[cfg(feature = "lua51")]
  CompilerVersion {
    release: "5.1.5",
    program: Program::Bundled,
    default_for: Some(LuaVersion::Lua51),
  },
  #[cfg(feature = "lua52")]
  CompilerVersion {
    release: "5.2.4",
    program: Program::External("luac5.2"),
    default_for: Some(LuaVersion::Lua52),
  },
  #[cfg(feature = "lua53")]
  CompilerVersion {
    release: "5.3.6",
    program: Program::External("luac5.3"),
    default_for: Some(LuaVersion::Lua53),
  },
  #[cfg(feature = "lua54")]
  CompilerVersion {
    release: "5.4.9",
    program: Program::External("luac5.4"),
    default_for: Some(LuaVersion::Lua54),
  },
  #[cfg(feature = "lua55")]
  CompilerVersion {
    release: "5.5.1",
    program: Program::External("luac5.5"),
    default_for: Some(LuaVersion::Lua55),
  },
];

// Another workspace member can enable more decoders in core. Only versions
// selected by this CLI have a default verification program in RELEASES.
pub(super) fn enabled_versions() -> impl Iterator<Item = LuaVersion> {
  RELEASES.iter().filter_map(|release| release.default_for)
}

impl ValueEnum for CompilerVersion {
  fn value_variants<'a>() -> &'a [Self] {
    RELEASES
  }

  fn to_possible_value(&self) -> Option<PossibleValue> {
    Some(PossibleValue::new(self.release))
  }
}

impl Program {
  fn open(self, requested: Option<CompilerVersion>) -> Result<Compiler> {
    match self {
      #[cfg(feature = "lua51")]
      Self::Bundled => Ok(Compiler {
        version: LuaVersion::Lua51,
        label: BUNDLED_COMPILER.to_owned(),
        backend: Backend::Bundled(BundledCompiler::default()),
      }),
      Self::External(name) => Compiler::external(Path::new(name), requested),
    }
  }
}

pub(super) struct DefaultCompiler {
  version: LuaVersion,
  program: Program,
  cached: OnceCell<Result<Compiler>>,
}

pub(super) enum Compilers {
  Selected(Compiler),
  Auto(Vec<DefaultCompiler>),
}

impl Compilers {
  pub(super) fn select(program: Option<&Path>, requested: Option<CompilerVersion>) -> Result<Self> {
    if let Some(program) = program {
      return Ok(Self::Selected(Compiler::external(program, requested)?));
    }
    if let Some(target) = requested {
      return Ok(Self::Selected(target.program.open(Some(target))?));
    }
    let defaults = RELEASES
      .iter()
      .filter_map(|target| {
        Some(DefaultCompiler {
          version: target.default_for?,
          program: target.program,
          cached: OnceCell::new(),
        })
      })
      .collect();
    Ok(Self::Auto(defaults))
  }

  pub(super) fn for_chunk(&self, chunk: &Chunk) -> Result<Option<&Compiler>> {
    self.for_version(chunk.version())
  }

  // Validate an explicit compiler even when the mode skips verification.
  // Do not probe automatic compilers for listings or unannotated output.
  pub(super) fn check_selection(&self, chunk: &Chunk) -> Result<()> {
    if matches!(self, Self::Selected(_)) {
      self.for_chunk(chunk)?;
    }
    Ok(())
  }

  pub(super) fn for_source(&self, requested: Option<LuaVersion>) -> Result<&Compiler> {
    let version = match (requested, self) {
      (Some(v), _) => v,
      (None, Self::Selected(compiler)) => compiler.version,
      _ => anyhow::bail!("choose --dialect for source input"),
    };
    self
      .for_version(version)?
      .with_context(|| missing_compiler(version))
  }

  fn for_version(&self, version: LuaVersion) -> Result<Option<&Compiler>> {
    let compiler = match self {
      Self::Selected(compiler) => compiler,
      Self::Auto(defaults) => {
        let Some(slot) = defaults.iter().find(|slot| slot.version == version) else {
          return Ok(None);
        };
        // An automatic program can be any patch release of its dialect.
        match slot.cached.get_or_init(|| slot.program.open(None)) {
          Ok(compiler) => compiler,
          Err(e) if e.is::<ProgramMissing>() => return Ok(None),
          Err(e) => anyhow::bail!("{e:#}"),
        }
      }
    };
    ensure!(
      compiler.version == version,
      "Lua {version} chunk requires a matching compiler, got Lua {}",
      compiler.version
    );
    Ok(Some(compiler))
  }
}

pub(super) fn missing_compiler(version: LuaVersion) -> String {
  match RELEASES
    .iter()
    .find(|target| target.default_for == Some(version))
    .map(|target| target.program)
  {
    Some(Program::External(name)) => {
      format!("Lua {version} verification requires {name} on PATH or --luac PROGRAM")
    }
    _ => format!("Lua {version} verification requires --luac PROGRAM"),
  }
}

pub(super) struct Compiler {
  version: LuaVersion,
  label: String,
  backend: Backend,
}

enum Backend {
  #[cfg(feature = "lua51")]
  Bundled(BundledCompiler),
  External(Luac),
}

struct Luac {
  program: PathBuf,
  source_dir: tempfile::TempDir,
}

impl Compiler {
  fn external(program: &Path, requested: Option<CompilerVersion>) -> Result<Self> {
    let luac = Luac {
      program: program.to_owned(),
      source_dir: tempfile::tempdir()?,
    };
    let probe = luac
      .compile(b"return")
      .with_context(|| format!("check Lua compiler at {}", program.display()))?;
    let version = probe.version();
    ensure!(
      enabled_versions().any(|v| v == version),
      deluac_core::Error::VersionDisabled(version)
    );
    let detected = luac.release();
    if let Some(requested) = requested {
      ensure!(
        detected.as_deref() == Some(requested.release),
        "expected Lua {} from {}, got {}",
        requested.release,
        program.display(),
        detected.as_deref().unwrap_or("unknown version")
      );
    }
    let release = detected.unwrap_or_else(|| version.to_string());
    ensure!(
      release == version.to_string() || release.starts_with(&format!("{version}.")),
      "compiler version disagrees with bytecode header"
    );
    Ok(Self {
      version,
      label: format!("Lua {release} (external)"),
      backend: Backend::External(luac),
    })
  }

  pub(super) fn label(&self) -> &str {
    &self.label
  }

  pub(super) fn solve(
    &self,
    chunk: &Chunk,
    options: &SourceOptions,
    name: &Path,
  ) -> Result<SolvedSource> {
    solve_roundtrip_with_options(chunk, options.encoding, &options.generate, |source| {
      self.compile(source, name)
    })
    .map_err(|error| match error {
      SolveError::Compiler(error) => error,
      SolveError::Decompile(error) => error.into(),
    })
  }

  pub(super) fn compile(&self, source: &[u8], name: &Path) -> Result<Chunk> {
    match &self.backend {
      #[cfg(feature = "lua51")]
      Backend::Bundled(compiler) => Ok(compiler.compile(source, &name.to_string_lossy())?),
      Backend::External(luac) => {
        let mut chunk = luac.compile(source)?;
        rename(&mut chunk.main, name.to_string_lossy().as_bytes());
        Ok(chunk)
      }
    }
  }
}

// Lua 5.2 stores the temporary filename in every child prototype.
// Keep inherited names empty when a compiler omits them.
fn rename(f: &mut Function, name: &[u8]) {
  if !f.source.is_empty() {
    f.source.clear();
    f.source.extend_from_slice(name);
    f.source.push(0);
  }
  for child in &mut f.children {
    rename(child, name);
  }
}

/// Only a missing executable permits unverified source. A missing input,
/// compiler output or temporary directory is a separate error.
#[derive(Debug)]
struct ProgramMissing;

impl std::fmt::Display for ProgramMissing {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str("compiler program not found")
  }
}

impl Luac {
  fn compile(&self, source: &[u8]) -> Result<Chunk> {
    // A file avoids pipe backpressure for arbitrarily large source.
    let input = self.source_dir.path().join("source.lua");
    fs::write(&input, source)?;
    // Luac opens its output file in binary mode on every host.
    let compiled = tempfile::NamedTempFile::new_in(self.source_dir.path())?.into_temp_path();
    let output = Command::new(&self.program)
      .arg("-o")
      .arg(compiled.as_os_str())
      .arg(&input)
      .stdin(Stdio::null())
      .output()
      .map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => anyhow::Error::new(error).context(ProgramMissing),
        _ => error.into(),
      })
      .with_context(|| format!("run {}", self.program.display()))?;
    ensure!(
      output.status.success(),
      "{} exited with {}: {}",
      self.program.display(),
      output.status,
      String::from_utf8_lossy(&output.stderr).trim()
    );
    let bytes = fs::read(&compiled).context("read luac output")?;
    Chunk::decode(&bytes).context("decode recompiled chunk")
  }

  fn release(&self) -> Option<String> {
    let output = Command::new(&self.program)
      .arg("-v")
      .stdin(Stdio::null())
      .output()
      .ok()?;
    if !output.status.success() {
      return None;
    }
    [output.stdout, output.stderr]
      .iter()
      .find_map(|stream| parse_release(stream).map(str::to_owned))
  }
}

fn parse_release(banner: &[u8]) -> Option<&str> {
  let version = std::str::from_utf8(banner)
    .ok()?
    .trim_start()
    .strip_prefix("Lua ")?
    .split_whitespace()
    .next()?;
  let mut parts = version.split('.');
  for _ in 0..3 {
    let part = parts.next()?;
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
      return None;
    }
  }
  parts.next().is_none().then_some(version)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn each_supported_dialect_has_one_default() {
    for version in [
      LuaVersion::Lua51,
      LuaVersion::Lua52,
      LuaVersion::Lua53,
      LuaVersion::Lua54,
      LuaVersion::Lua55,
    ] {
      let defaults: Vec<_> = RELEASES
        .iter()
        .filter(|target| target.default_for == Some(version))
        .collect();
      let prefix = format!("{version}.");
      let enabled = RELEASES.iter().any(|r| r.release.starts_with(&prefix));
      assert_eq!(defaults.len(), usize::from(enabled));
      if let Some(default) = defaults.first() {
        assert!(default.release.starts_with(&prefix));
        assert!(version.is_enabled());
        assert!(deluac_decompiler::supports(version));
      }
    }
    for target in RELEASES {
      let selected = CompilerVersion::from_str(target.release, false).unwrap();
      assert_eq!(selected.release, target.release);
      #[cfg(feature = "lua51")]
      if matches!(target.program, Program::Bundled) {
        assert_eq!(
          BUNDLED_COMPILER,
          format!("Lua {} (bundled)", target.release)
        );
      }
    }
  }

  #[test]
  fn compiler_banner_and_supported_cli_releases_are_independent() {
    for release in [
      "5.1.2", "5.2.4", "5.3.0", "5.3.3", "5.3.6", "5.4.9", "5.5.1",
    ] {
      let banner = format!("  Lua {release}  Copyright\n");
      assert_eq!(parse_release(banner.as_bytes()), Some(release));
    }
    assert!(CompilerVersion::from_str("5.3.123", false).is_err());
    for bad in [
      "Lua",
      "Lua 5.3",
      "Lua 5..1",
      "Lua 5.3.",
      "Lua 5.3.rc",
      "Lua 5.3.6.0",
    ] {
      assert_eq!(parse_release(bad.as_bytes()), None);
    }
  }

  #[cfg(feature = "lua51")]
  #[test]
  fn automatic_selection_lazily_reuses_only_the_requested_dialect() -> Result<()> {
    let chunk = BundledCompiler::default().compile(b"return 1", "input")?;
    let compilers = Compilers::select(None, None)?;
    let Compilers::Auto(defaults) = &compilers else {
      panic!("expected automatic selection")
    };
    assert!(defaults.iter().all(|slot| slot.cached.get().is_none()));
    let first = compilers.for_chunk(&chunk)?.unwrap();
    assert_eq!(first.label(), BUNDLED_COMPILER);
    assert!(std::ptr::eq(first, compilers.for_chunk(&chunk)?.unwrap()));
    for slot in defaults {
      assert_eq!(slot.cached.get().is_some(), slot.version == chunk.version());
    }
    Ok(())
  }
}
