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
pub use metadata::write_verified_source;
pub use solve::{solve_roundtrip, solve_roundtrip_with_encoding, SolvedSource};

use crate::func::{Chunk, Constant, Layout};
use crate::listing::literal;
use crate::Result;
use std::io::Write;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum OptimizationLevel {
  /// Favor the original compiler's register allocation.
  #[default]
  Roundtrip,
  /// Remove dead scalar initializers and fold equivalent return branches.
  Readable,
}

/// Reconstruct source without running a compiler. Use [reconstruct_with_compiler]
/// to include verification results from a compiler supplied by the caller.
pub fn reconstruct(chunk: &Chunk, out: &mut impl Write) -> Result<()> {
  reconstruct_with_optimization(chunk, out, OptimizationLevel::default())
}

pub fn reconstruct_with_optimization(
  chunk: &Chunk,
  out: &mut impl Write,
  optimization: OptimizationLevel,
) -> Result<()> {
  write_unverified_source(chunk, out, optimization, EncodingOptions::default())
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

/// Verify using a caller-supplied compiler. A compiler failure is recorded
/// in the output so the reconstructed text remains available for inspection.
/// Use [solve_roundtrip] to propagate the compiler error instead.
pub fn reconstruct_with_compiler<E>(
  chunk: &Chunk,
  out: &mut impl Write,
  optimization: OptimizationLevel,
  compiler: &str,
  compile: impl FnOnce(&[u8]) -> std::result::Result<Chunk, E>,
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
pub fn reconstruct_with_compiler_and_encoding<E>(
  chunk: &Chunk,
  out: &mut impl Write,
  optimization: OptimizationLevel,
  encoding: EncodingOptions,
  compiler: &str,
  compile: impl FnOnce(&[u8]) -> std::result::Result<Chunk, E>,
) -> Result<()> {
  let mut source = Vec::new();
  render_source_with_encoding(chunk, &mut source, optimization, encoding)?;
  // Preserve the source for inspection if the compiler cannot verify it.
  let compiled = compile(&source).ok();
  write_verified_source(
    chunk,
    &source,
    compiled.as_ref(),
    compiler,
    optimization,
    out,
  )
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
  let main = crate::bytecode::NormalizedPrototype::from_chunk(chunk)?;
  let root = crate::ir::Node::lift(&main, optimization);
  let encoding = LiteralEncoding::new(&chunk.main, encoding);
  crate::render::write_node(chunk.layout, &root, out, encoding, None).map(|_| ())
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
      // A decimal exponent can overflow directly to infinity on every
      // supported float build. Division by zero emits a DIV instruction.
      "inf" => "1e999".into(),
      "-inf" => "-1e999".into(),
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
