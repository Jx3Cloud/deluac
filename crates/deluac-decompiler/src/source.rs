//! Reconstruct executable Lua source. Each basic block contains ordinary
//! Lua expressions. Block transitions preserve arbitrary branches in stripped
//! prototypes, including branches which cannot be expressed as a single loop.
mod blocks;
mod encoding;
mod header;
mod metadata;
mod options;
mod solve;

pub(super) use blocks::prototype;
pub(super) use encoding::RenderOptions;

pub use crate::ir::compare::{compare_ir, IrComparison};
pub use encoding::{
  legacy_path_alternative, EncodingOptions, OutputEncoding, StringDecoder, StringEncoding,
};
pub use header::{Header, HeaderError};
pub(crate) use header::{Role, Signature};
pub use metadata::write_verified_source;
pub use options::{
  FunctionComments, GenerateOptions, NamingMode, NumberFormat, QuoteStyle, ReadabilityOptions,
  SourceOptions, TableCellAlign, TableStyle,
};
pub use solve::{
  solve_roundtrip, solve_roundtrip_with_encoding, solve_roundtrip_with_options, SolvedSource,
};

use crate::func::{Chunk, Constant, Layout};
use crate::listing::literal;
use crate::Result;
use std::io::Write;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum OptimizationLevel {
  /// Favor the original compiler's register allocation.
  #[default]
  Roundtrip,
  /// Simplify initializers, constructors, expressions and returns for readability.
  /// These rewrites can change executable bytecode. Retry a function with
  /// [Self::Roundtrip] to preserve observable releases, recover captured
  /// bindings without extra tables or restore structured control flow.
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
  write_unverified_header(chunk, optimization, out)?;
  render_source_with_encoding(chunk, out, optimization, encoding)
}

/// Annotate already rendered source when no matching compiler is available.
pub fn write_unverified_header(
  chunk: &Chunk,
  optimization: OptimizationLevel,
  out: &mut impl Write,
) -> Result<()> {
  metadata::write_header(chunk, optimization, out)?;
  writeln!(out, "-- Verification skipped (no matching compiler).")?;
  Ok(())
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
  render_source_with_options(
    chunk,
    out,
    &SourceOptions {
      optimization,
      encoding,
      ..Default::default()
    },
  )
}

/// Write Lua source using the selected dialect's renderer without running Lua.
pub fn render_source_with_options(
  chunk: &Chunk,
  out: &mut impl Write,
  options: &SourceOptions,
) -> Result<()> {
  render_prototype(chunk, 0, out, options)
}

/// Render one prototype by its [Chunk::prototypes] ID. The main prototype
/// produces a complete script. A child produces an anonymous function expression
/// with its upvalues left free in the enclosing scope.
pub fn render_prototype(
  chunk: &Chunk,
  id: usize,
  out: &mut impl Write,
  options: &SourceOptions,
) -> Result<()> {
  crate::inspection::Normalized::new(chunk, id, options)?
    .lift()
    .render(out)
}

/// Like [render_prototype], with API declarations for readable names. Use ID
/// zero for the entire chunk. The header has no effect on round-trip output.
pub fn render_prototype_with_header(
  chunk: &Chunk,
  id: usize,
  out: &mut impl Write,
  options: &SourceOptions,
  header: &Header,
) -> Result<()> {
  crate::inspection::Normalized::new(chunk, id, options)?
    .lift()
    .render_with_header(out, header)
}

pub(super) fn lua_literal(k: &Constant, layout: Layout, encoding: &RenderOptions) -> String {
  // Lua parses the decimal magnitude of the minimum signed integer
  // as a float. The hexadecimal representation uses integer wraparound.
  match (k, layout.integer) {
    (Constant::Integer(i64::MIN), Some(8)) => return "0x8000000000000000".into(),
    (Constant::Integer(n), Some(4)) if *n == i64::from(i32::MIN) => return "0x80000000".into(),
    _ => {}
  }
  let value = literal(k, layout);
  if encoding.generate.number_format == NumberFormat::Hex && k.is_number() && value != "-0" {
    // Keep the decimal point of floats on dialects with a distinct integer type.
    if let Ok(number) = value.parse::<i64>() {
      let sign = if number < 0 { "-" } else { "" };
      return format!("{sign}0x{:x}", number.unsigned_abs());
    }
  }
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
