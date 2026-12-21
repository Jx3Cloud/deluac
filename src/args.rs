//! Command-line parsing and precedence. Explicit flags override preset values.
use crate::compiler::{self, CompilerVersion};
use anyhow::{ensure, Context, Result};
use clap::{
  builder::{PossibleValue, PossibleValuesParser, TypedValueParser},
  ArgGroup, Parser, ValueEnum,
};
use deluac_core::LuaVersion;
use deluac_decompiler::source::{
  EncodingOptions, FunctionComments, GenerateOptions, Header, NamingMode, NumberFormat,
  OptimizationLevel, OutputEncoding, QuoteStyle, ReadabilityOptions, SourceOptions, StringEncoding,
  TableCellAlign, TableStyle,
};
use std::{
  num::NonZeroUsize,
  path::{Path, PathBuf},
};

/// Decompile Lua bytecode, inspect its instructions or verify a round trip.
#[derive(Parser)]
#[command(name = "deluac", version, after_help = version_help())]
#[command(group(ArgGroup::new("input_kind").required(true).args(["path", "input", "source"])))]
#[command(group(ArgGroup::new("mode").args(["disassemble", "list_protos", "roundtrip"])))]
pub struct Args {
  /// Compiled chunk, directory with -o, or - for stdin.
  #[arg(value_name = "INPUT", help_heading = "Input")]
  path: Option<PathBuf>,
  /// Read bytecode from this file, directory, or - for stdin.
  #[arg(short, long, help_heading = "Input")]
  input: Option<PathBuf>,
  /// Compile Lua source first. Select a dialect with -D or a release with --lua-version.
  #[arg(short, long, value_name = "SOURCE", help_heading = "Input")]
  pub source: Option<PathBuf>,
  /// Accept a dotted or compact dialect name, or detect it from a binary header.
  #[arg(
    short = 'D',
    long,
    value_enum,
    default_value = "auto",
    help_heading = "Input"
  )]
  dialect: Dialect,
  /// Use this external compiler for source input or verification.
  #[arg(short, long, value_name = "PROGRAM", help_heading = "Input")]
  pub luac: Option<PathBuf>,
  /// Select the exact compiler release for compilation and verification.
  #[arg(long, value_enum, help_heading = "Input")]
  pub lua_version: Option<CompilerVersion>,
  /// Strip debug tables after compiling source (default true).
  #[arg(long, requires = "source", num_args=0..=1, value_name="BOOL", default_missing_value="true", help_heading = "Input")]
  pub strip: Option<bool>,
  /// In permissive mode allow data after the first complete chunk.
  #[arg(short, long, value_enum, help_heading = "Input")]
  pub parse_mode: Option<Mode>,
  /// Ignore source locations and debug names after validating the chunk.
  #[arg(long, help_heading = "Input")]
  pub ignore_debug: bool,
  /// Interpret Lua string bytes using a codec or detect UTF-8 and GB18030.
  #[arg(
    long,
    default_value = "auto",
    value_name = "ENCODING",
    help_heading = "Input"
  )]
  pub string_encoding: StringEncoding,
  /// Encode Lua output using an ASCII-compatible codec.
  #[arg(
    long,
    default_value = "utf-8",
    value_name = "ENCODING",
    help_heading = "Output"
  )]
  pub output_encoding: OutputEncoding,
  /// Print the instruction listing instead of Lua source.
  #[arg(long, help_heading = "Inspection")]
  pub disassemble: bool,
  /// List instructions of functions starting on this source line.
  #[arg(long, conflicts_with_all=["roundtrip","list_protos","proto","ignore_debug"], help_heading = "Inspection")]
  pub line: Option<u64>,
  /// List function IDs, parents, line ranges and sizes. JSON includes string constants.
  #[arg(long, help_heading = "Inspection")]
  pub list_protos: bool,
  /// Select a function by its zero-based preorder ID.
  #[arg(long, conflicts_with_all=["roundtrip", "list_protos"], help_heading = "Inspection")]
  pub proto: Option<usize>,
  #[command(flatten)]
  pub debug: DebugArgs,
  #[command(flatten)]
  pub style: StyleArgs,
  /// Write to a file or reconstruct a directory into a new tree.
  #[arg(short, long, value_name = "OUTPUT", help_heading = "Output")]
  pub output: Option<PathBuf>,
  /// Text or JSON for source, inspection and directory summaries. Round trips use JSON Lines.
  #[arg(long, value_enum, default_value = "text", help_heading = "Output")]
  pub format: Format,
  /// Directory decompilation workers (default available CPUs).
  #[arg(short, long, help_heading = "Output")]
  pub jobs: Option<NonZeroUsize>,
  /// Recompile and compare executable bytecode. Emit a JSON Lines report.
  #[arg(long, help_heading = "Verification")]
  pub roundtrip: bool,
  /// Fail when any recompiled chunk differs.
  #[arg(long, requires = "roundtrip", help_heading = "Verification")]
  pub require_identical: bool,
  /// Export recompiled chunks in their original layouts.
  #[arg(
    long,
    requires = "roundtrip",
    value_name = "NEW_DIRECTORY",
    help_heading = "Verification"
  )]
  pub recompiled_dir: Option<PathBuf>,
  /// Include the first mismatch in each differing function.
  #[arg(long, requires = "roundtrip", help_heading = "Verification")]
  pub roundtrip_details: bool,
  /// Include structured IR comparisons.
  #[arg(long, requires = "roundtrip", help_heading = "Verification")]
  pub compare_ir: bool,
  /// Search for source with matching executable bytecode. Requires -O0.
  #[arg(long, conflicts_with_all=["list_protos","disassemble","line","proto"],help_heading = "Verification")]
  pub solve: bool,
}

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
pub enum Format {
  Text,
  Json,
}

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
pub enum Mode {
  Strict,
  Permissive,
}

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
pub enum Comment {
  #[value(alias = "false")]
  None,
  Minimal,
  #[value(alias = "true")]
  Full,
}

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
enum Preset {
  Readable,
  Exact,
  Ai,
}

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
pub enum Detail {
  Summary,
  Normal,
  Verbose,
}

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
pub enum Color {
  Auto,
  Always,
  Never,
}

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
  #[value(alias = "parse")]
  Parser,
  #[value(alias = "transform")]
  Transformer,
  Analysis,
  Ast,
  Generate,
}

impl Stage {
  pub fn name(self) -> &'static str {
    match self {
      Self::Parser => "parser",
      Self::Transformer => "transformer",
      Self::Analysis => "analysis",
      Self::Ast => "ast",
      Self::Generate => "generate",
    }
  }
}

#[derive(clap::Args, Debug)]
#[command(next_help_heading = "Debug")]
pub struct DebugArgs {
  /// Dump the final requested stage.
  #[arg(short, long)]
  pub debug: bool,
  /// Dump one or more stages, separated by commas.
  #[arg(long, value_enum, value_delimiter = ',')]
  pub dump: Vec<Stage>,
  /// Stop after this stage.
  #[arg(long, value_enum, default_value = "generate")]
  pub stop_after: Stage,
  /// Show before and after snapshots of selected passes.
  #[arg(long, value_delimiter=',', value_parser=["normalize","simplify","expose-labels","readable","trim-return"])]
  pub dump_pass: Vec<String>,
  /// Limit child expansion in debug dumps to N levels, or all.
  #[arg(long, value_name="N|all", value_parser=depth)]
  pub proto_depth: Option<usize>,
  /// Detail level for stage dumps.
  #[arg(long, value_enum)]
  pub detail: Option<Detail>,
  /// Color stage headings.
  #[arg(short, long, value_enum)]
  pub color: Option<Color>,
  /// Report elapsed time by pipeline stage.
  #[arg(short, long)]
  pub timing: bool,
}

fn depth(s: &str) -> Result<usize, String> {
  if s == "all" {
    Ok(usize::MAX)
  } else {
    s.parse()
      .map_err(|_| "expected a non-negative depth or all".into())
  }
}

impl DebugArgs {
  pub fn active(&self) -> bool {
    self.debug
      || !self.dump.is_empty()
      || !self.dump_pass.is_empty()
      || self.detail.is_some()
      || self.color.is_some()
      || self.timing
      || self.stop_after != Stage::Generate
  }

  pub fn shows(&self, stage: Stage) -> bool {
    self.dump.contains(&stage)
      || self.dump.is_empty()
        && stage == self.stop_after
        && (self.debug || self.detail.is_some() || self.color.is_some())
  }
}

// Keep clap out of the SDK while advertising the accepted spellings in --help.
fn choices<T: Copy + Send + Sync + 'static>(
  values: &'static [(&'static str, T)],
) -> impl TypedValueParser<Value = T> {
  PossibleValuesParser::new(values.iter().map(|p| p.0).collect::<Vec<_>>())
    .map(move |name| values.iter().find(|p| p.0 == name).unwrap().1)
}

#[derive(clap::Args, Debug)]
#[command(next_help_heading = "Generate")]
pub struct StyleArgs {
  /// Apply defaults before individual flags. Exact selects strict handling and numbered fallback names.
  #[arg(long, value_enum)]
  preset: Option<Preset>,
  /// 0 favors bytecode round trips. 3 simplifies Lua and may change the bytecode.
  #[arg(short='O', long, value_parser=["0","3"])]
  opt_level: Option<String>,
  /// Report a rendering failure as an error or return a marked diagnostic listing.
  #[arg(short, long, value_enum)]
  pub generate_mode: Option<Mode>,
  /// Fallback names when local debug names are unavailable.
  #[arg(short, long, value_parser=choices(&[("heuristic",NamingMode::Heuristic),("simple",NamingMode::Simple),("debug-like",NamingMode::DebugLike)]))]
  naming_mode: Option<NamingMode>,
  /// Read UTF-8 Lua declarations for heuristic names at -O3. May be repeated.
  #[arg(long, value_name = "FILE")]
  pub header: Vec<PathBuf>,
  /// Include the function ID in numbered names (default true).
  #[arg(long, num_args=0..=1, value_name="BOOL", default_missing_value="true")]
  debug_like_include_function: Option<bool>,
  /// Spaces per indentation level.
  #[arg(long, value_parser=clap::value_parser!(u16).range(0..=64))]
  indent_width: Option<u16>,
  /// Preferred line width for breakable expressions and constructors.
  #[arg(long)]
  max_line_length: Option<NonZeroUsize>,
  /// String literal delimiter.
  #[arg(long, value_parser=choices(&[("prefer-double",QuoteStyle::PreferDouble),("prefer-single",QuoteStyle::PreferSingle),("min-escape",QuoteStyle::MinEscape)]))]
  quote_style: Option<QuoteStyle>,
  /// Show readable string literals when the bytes round-trip through the output codec.
  #[arg(long, num_args=0..=1, value_name="BOOL", default_missing_value="true")]
  readable_strings: Option<bool>,
  /// Format integer literals.
  #[arg(long, value_parser=choices(&[("decimal",NumberFormat::Decimal),("hex",NumberFormat::Hex)]))]
  number_format: Option<NumberFormat>,
  /// Layout of table constructors.
  #[arg(long, value_parser=choices(&[("compact",TableStyle::Compact),("balanced",TableStyle::Balanced),("aligned",TableStyle::Aligned),("expanded",TableStyle::Expanded)]))]
  table_style: Option<TableStyle>,
  /// Align record keys in multi-line aligned tables.
  #[arg(long, num_args=0..=1, value_name="BOOL", default_missing_value="true")]
  table_align_eq: Option<bool>,
  /// Maximum gap before = when aligning keys.
  #[arg(long)]
  table_align_eq_max_spaces: Option<usize>,
  /// Elide explicit consecutive integer keys for safe scalar constructors.
  #[arg(long, num_args=0..=1, value_name="BOOL", default_missing_value="true")]
  table_drop_index_keys: Option<bool>,
  /// Maximum row width for aligned tables.
  #[arg(long)]
  table_align_width: Option<NonZeroUsize>,
  /// Longest string to include in a table grid.
  #[arg(long)]
  table_align_string_width: Option<usize>,
  /// Horizontal cell alignment for table grids.
  #[arg(long, value_parser=choices(&[("auto",TableCellAlign::Auto),("left",TableCellAlign::Left),("right",TableCellAlign::Right)]))]
  table_align_cells: Option<TableCellAlign>,
  /// Header and function information (false = none, true = full).
  #[arg(long, value_enum)]
  pub comment: Option<Comment>,
  /// Complexity limit for inline return values.
  #[arg(long)]
  return_inline_max_complexity: Option<usize>,
  /// Complexity limit for inline table indexes.
  #[arg(long)]
  index_inline_max_complexity: Option<usize>,
  /// Complexity limit for inline arguments.
  #[arg(long)]
  args_inline_max_complexity: Option<usize>,
  /// Complexity limit for inline access bases.
  #[arg(long)]
  access_base_inline_max_complexity: Option<usize>,
}

#[derive(Debug)]
pub struct Settings {
  pub source: SourceOptions,
  pub header: Header,
  pub comment: Comment,
  pub parse: Mode,
  pub generate: Mode,
  pub dialect: Option<LuaVersion>,
  pub ignore_debug: bool,
}

impl Args {
  pub fn input(&self) -> &Path {
    self
      .path
      .as_deref()
      .or(self.input.as_deref())
      .or(self.source.as_deref())
      .unwrap()
  }

  fn validate(&self, settings: &Settings) -> Result<()> {
    let directory = self.input().is_dir() && self.input() != Path::new("-");
    let inspect = self.disassemble || self.line.is_some() || self.list_protos;
    ensure!(
      self.source.is_none() || !directory,
      "--source expects one Lua file or stdin"
    );
    ensure!(
      self.source.is_none() || settings.dialect.is_some() || self.lua_version.is_some(),
      "--source requires --dialect or --lua-version to select a compiler"
    );
    ensure!(
      !self.solve || settings.source.optimization == OptimizationLevel::Roundtrip,
      "--solve requires -O0"
    );
    ensure!(
      !self.debug.active() || !(inspect || self.roundtrip || self.solve),
      "debug stages cannot be combined with listings, --roundtrip or --solve"
    );
    ensure!(
      self
        .debug
        .dump
        .iter()
        .all(|stage| *stage <= self.debug.stop_after),
      "--dump requests a stage beyond --stop-after"
    );
    for pass in &self.debug.dump_pass {
      let stage = if pass == "normalize" {
        Stage::Transformer
      } else {
        Stage::Ast
      };
      ensure!(
        stage <= self.debug.stop_after,
        "--dump-pass {pass} runs after the requested stop stage"
      );
    }
    ensure!(
      self.jobs.is_none() || directory && !self.roundtrip,
      "--jobs requires a directory of chunks to decompile"
    );
    ensure!(
      self.debug.proto_depth.is_none() || self.debug.active(),
      "--proto-depth requires debug output"
    );
    if directory {
      ensure!(
        self.roundtrip || self.output.is_some(),
        "for a directory, use --output <NEW_DIRECTORY>"
      );
      ensure!(
        !(inspect || self.debug.active() || self.proto.is_some()),
        "inspection requires a single input"
      );
    }
    if self.roundtrip {
      ensure!(
        !self.ignore_debug && settings.parse == Mode::Strict,
        "--roundtrip requires a complete chunk with its original debug tables"
      );
    }
    if self.format == Format::Json && !directory && !self.roundtrip && !inspect {
      ensure!(
        self.output_encoding == OutputEncoding::Utf8,
        "JSON source requires UTF-8 output"
      );
    }
    Ok(())
  }

  pub fn settings(&self) -> Result<Settings> {
    let style = &self.style;
    let mut generate = GenerateOptions::default();
    let mut comment = Comment::Minimal;
    let mut parse = Mode::Strict;
    let mut mode = Mode::Permissive;
    match style.preset {
      Some(Preset::Readable) => {
        generate.table_style = TableStyle::Aligned;
        generate.table_drop_index_keys = true;
      }
      Some(Preset::Exact) => {
        parse = Mode::Strict;
        mode = Mode::Strict;
        comment = Comment::Full;
        generate.naming_mode = NamingMode::DebugLike;
        generate.readable_strings = false;
      }
      Some(Preset::Ai) => {
        generate.table_style = TableStyle::Compact;
        generate.table_drop_index_keys = true;
      }
      None => {}
    }
    macro_rules! override_fields {
      ($($field:ident),*) => { $(if let Some(value) = style.$field {generate.$field = value;})* };
    }
    override_fields!(
      naming_mode,
      debug_like_include_function,
      quote_style,
      readable_strings,
      number_format,
      table_style,
      table_align_eq,
      table_align_eq_max_spaces,
      table_drop_index_keys,
      table_align_string_width,
      table_align_cells
    );
    if let Some(width) = style.indent_width {
      generate.indent_width = width.into();
    }
    generate.max_line_length = style.max_line_length.map(NonZeroUsize::get);
    generate.table_align_width = style.table_align_width.map(NonZeroUsize::get);
    generate.readability = ReadabilityOptions {
      return_inline_max_complexity: style.return_inline_max_complexity,
      index_inline_max_complexity: style.index_inline_max_complexity,
      args_inline_max_complexity: style.args_inline_max_complexity,
      access_base_inline_max_complexity: style.access_base_inline_max_complexity,
    };
    let comment = style.comment.unwrap_or(comment);
    generate.use_definition_lines = !self.ignore_debug;
    generate.function_comments = match comment {
      Comment::None => FunctionComments::None,
      Comment::Minimal => FunctionComments::Lines,
      Comment::Full => FunctionComments::Full,
    };
    let source = SourceOptions {
      optimization: if style.opt_level.as_deref() == Some("3") {
        OptimizationLevel::Readable
      } else {
        OptimizationLevel::Roundtrip
      },
      encoding: EncodingOptions {
        strings: self.string_encoding,
        output: self.output_encoding,
      },
      generate,
    };
    let mut settings = Settings {
      source,
      header: Header::default(),
      comment,
      parse: self.parse_mode.unwrap_or(parse),
      generate: style.generate_mode.unwrap_or(mode),
      dialect: self.dialect.0,
      ignore_debug: self.ignore_debug,
    };
    self.validate(&settings)?;
    for path in &style.header {
      let text =
        std::fs::read_to_string(path).with_context(|| format!("read header {}", path.display()))?;
      settings
        .header
        .extend(&text)
        .with_context(|| format!("parse header {}", path.display()))?;
    }
    Ok(settings)
  }
}

#[derive(Clone, Copy, Debug)]
struct Dialect(Option<LuaVersion>);
impl ValueEnum for Dialect {
  fn value_variants<'a>() -> &'a [Self] {
    &[
      Self(None),
      #[cfg(feature = "lua51")]
      Self(Some(LuaVersion::Lua51)),
      #[cfg(feature = "lua52")]
      Self(Some(LuaVersion::Lua52)),
      #[cfg(feature = "lua53")]
      Self(Some(LuaVersion::Lua53)),
      #[cfg(feature = "lua54")]
      Self(Some(LuaVersion::Lua54)),
      #[cfg(feature = "lua55")]
      Self(Some(LuaVersion::Lua55)),
    ]
  }

  fn to_possible_value(&self) -> Option<PossibleValue> {
    let Some(version) = self.0 else {
      return Some(PossibleValue::new("auto"));
    };
    let (label, alias, short) = match version {
      LuaVersion::Lua51 => ("lua5.1", "lua51", "5.1"),
      LuaVersion::Lua52 => ("lua5.2", "lua52", "5.2"),
      LuaVersion::Lua53 => ("lua5.3", "lua53", "5.3"),
      LuaVersion::Lua54 => ("lua5.4", "lua54", "5.4"),
      LuaVersion::Lua55 => ("lua5.5", "lua55", "5.5"),
    };
    Some(PossibleValue::new(label).alias(alias).alias(short))
  }
}

fn version_help() -> String {
  let names = compiler::enabled_versions()
    .map(|v| v.to_string())
    .collect::<Vec<_>>();
  if names.is_empty() {
    return "No Lua versions enabled. Rebuild with a version feature such as --features lua54."
      .into();
  }
  format!("Enabled Lua versions: {}", names.join(", "))
}
