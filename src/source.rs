//! Reconstruct executable Lua source. Each basic block contains ordinary
//! Lua expressions. Block transitions preserve arbitrary branches in stripped
//! prototypes, including branches which cannot be expressed as a single loop.
mod blocks;
mod encoding;
mod metadata;
mod solve;

pub(super) use blocks::prototype;
pub(super) use encoding::LiteralEncoding;

pub use crate::ir::compare::{compare_ir, IrComparison};
pub use encoding::{legacy_path_alternative, EncodingOptions, OutputEncoding, StringEncoding};
pub use metadata::{write_verified_source, BUNDLED_COMPILER};
pub use solve::{solve_roundtrip, solve_roundtrip_with_encoding, SolvedSource};

use crate::func::{Chunk, Constant, Layout, LuaVersion};
use crate::listing::literal;
use anyhow::Result;
use std::io::Write;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum OptimizationLevel {
  /// Favor the original compiler's register allocation.
  #[default]
  Roundtrip,
  /// Remove dead scalar initializers and fold equivalent return branches.
  Readable,
}

pub fn reconstruct(chunk: &Chunk, out: &mut impl Write) -> Result<()> {
  reconstruct_with_optimization(chunk, out, OptimizationLevel::default())
}

pub fn reconstruct_with_optimization(
  chunk: &Chunk,
  out: &mut impl Write,
  optimization: OptimizationLevel,
) -> Result<()> {
  if chunk.version() != LuaVersion::Lua51 {
    return write_unverified_source(chunk, out, optimization, EncodingOptions::default());
  }
  let lua = mlua::Lua::new();
  reconstruct_with_compiler(chunk, out, optimization, BUNDLED_COMPILER, |source| {
    let compiled = lua.load(source).into_function()?.dump(true);
    Chunk::decode(&compiled)
  })
}

/// Emit a reconstructed chunk when a matching compiler is unavailable.
pub fn write_unverified_source(
  chunk: &Chunk,
  out: &mut impl Write,
  optimization: OptimizationLevel,
  encoding: EncodingOptions,
) -> Result<()> {
  metadata::write_header(chunk, optimization, out)?;
  writeln!(out, "-- Verification skipped (no matching compiler).")?;
  render_source_with_encoding(chunk, out, optimization, encoding)
}

pub fn reconstruct_with_compiler(
  chunk: &Chunk,
  out: &mut impl Write,
  optimization: OptimizationLevel,
  compiler: &str,
  compile: impl FnOnce(&[u8]) -> Result<Chunk>,
) -> Result<()> {
  reconstruct_with_compiler_and_encoding(
    chunk,
    out,
    optimization,
    EncodingOptions::default(),
    compiler,
    compile,
  )
}

/// Render and verify source using the selected string and file encodings.
pub fn reconstruct_with_compiler_and_encoding(
  chunk: &Chunk,
  out: &mut impl Write,
  optimization: OptimizationLevel,
  encoding: EncodingOptions,
  compiler: &str,
  compile: impl FnOnce(&[u8]) -> Result<Chunk>,
) -> Result<()> {
  let mut source = Vec::new();
  render_source_with_encoding(chunk, &mut source, optimization, encoding)?;
  // Preserve the source for inspection if the compiler cannot verify it.
  let compiled = compile(&source).ok();
  Ok(write_verified_source(
    chunk,
    &source,
    compiled.as_ref(),
    compiler,
    optimization,
    out,
  )?)
}

/// Render Lua for a caller that performs its own bytecode comparison.
pub fn render_source(
  chunk: &Chunk,
  out: &mut impl Write,
  optimization: OptimizationLevel,
) -> Result<()> {
  render_source_with_encoding(chunk, out, optimization, EncodingOptions::default())
}

/// Render source in the selected file encoding for an independent bytecode check.
pub fn render_source_with_encoding(
  chunk: &Chunk,
  out: &mut impl Write,
  optimization: OptimizationLevel,
  encoding: EncodingOptions,
) -> Result<()> {
  let main = chunk.main.for_lift()?;
  let root = crate::ir::Node::lift(&main, optimization);
  let encoding = LiteralEncoding::new(&chunk.main, encoding);
  crate::render::write_node(chunk.layout, &root, out, optimization, encoding, None).map(|_| ())
}

pub(super) fn identifier(s: &[u8]) -> Option<&str> {
  let name = std::str::from_utf8(s.strip_suffix(&[0])?).ok()?;
  valid_identifier(name).then_some(name)
}

pub(crate) fn field_identifier<'a>(
  f: &crate::bytecode::NormalizedPrototype<'_>,
  s: &'a [u8],
) -> Option<&'a str> {
  identifier(s).filter(|name| *name != "goto" || f.version() == LuaVersion::Lua51)
}

pub(crate) fn valid_identifier(name: &str) -> bool {
  !(name.is_empty()
    || name.as_bytes()[0].is_ascii_digit()
    || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    || [
      "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "if", "in",
      "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
    ]
    .contains(&name))
}

pub(super) fn lua_literal(k: &Constant, layout: Layout, encoding: LiteralEncoding) -> String {
  // Lua parses the decimal magnitude of the minimum signed integer
  // as a float. The hexadecimal representation uses integer wraparound.
  match (k, layout.integer) {
    (Constant::Integer(i64::MIN), Some(8)) => return "0x8000000000000000".into(),
    (Constant::Integer(n), Some(4)) if *n == i64::from(i32::MIN) => return "0x80000000".into(),
    _ => {}
  }
  let value = literal(k, layout);
  if matches!(k, Constant::Number(_)) {
    return match value.as_str() {
      "inf" if layout.integer.is_some() => "1e999".into(),
      "-inf" if layout.integer.is_some() => "-1e999".into(),
      "inf" => "(1/0)".into(),
      "-inf" => "(-1/0)".into(),
      "NaN" => "(0/0)".into(),
      "-0" => "(-1/(1/0))".into(),
      _ => value,
    };
  }
  if let Some(raw) = k.as_string() {
    let bytes = raw.strip_suffix(&[0]).unwrap_or(raw);
    return encoding.string_literal(bytes, value);
  }
  value
}
