//! Source layout choices, independent of bytecode decoding and the output codec.
use super::{EncodingOptions, OptimizationLevel};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SourceOptions {
  pub optimization: OptimizationLevel,
  pub encoding: EncodingOptions,
  pub generate: GenerateOptions,
}

/// Names for slots without a usable debug name.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NamingMode {
  DebugLike,
  Simple,
  #[default]
  Heuristic,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum QuoteStyle {
  #[default]
  PreferDouble,
  PreferSingle,
  MinEscape,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NumberFormat {
  #[default]
  Decimal,
  Hex,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TableStyle {
  Compact,
  #[default]
  Balanced,
  Aligned,
  Expanded,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TableCellAlign {
  #[default]
  Auto,
  Left,
  Right,
}

/// Optional complexity limits for expressions in each syntactic position.
/// When a substitution would exceed its limit, keep the original temporary.
/// Operators, lookups, calls and constructed fields have a cost of one each.
/// Unset limits preserve the layout chosen by bytecode recovery.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ReadabilityOptions {
  pub return_inline_max_complexity: Option<usize>,
  pub index_inline_max_complexity: Option<usize>,
  pub args_inline_max_complexity: Option<usize>,
  pub access_base_inline_max_complexity: Option<usize>,
}

/// Optional annotations on reconstructed function expressions. All comments
/// use block delimiters so an inline function can still end on the same line.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FunctionComments {
  #[default]
  None,
  Lines,
  Full,
}

/// Formatting shared by normal generation and every round-trip candidate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GenerateOptions {
  pub function_comments: FunctionComments,
  /// Honor source ranges when formatting and annotating nested functions.
  pub use_definition_lines: bool,
  pub naming_mode: NamingMode,
  pub debug_like_include_function: bool,
  pub indent_width: usize,
  /// Preferred width in characters. Overrides the usual table and condition widths.
  /// Readable output also wraps long expressions at 100 characters by default,
  /// except in functions kept on a single source line.
  pub max_line_length: Option<usize>,
  pub quote_style: QuoteStyle,
  pub number_format: NumberFormat,
  pub readable_strings: bool,
  pub table_style: TableStyle,
  pub table_align_eq: bool,
  pub table_align_eq_max_spaces: usize,
  pub table_drop_index_keys: bool,
  pub table_align_width: Option<usize>,
  pub table_align_string_width: usize,
  pub table_align_cells: TableCellAlign,
  pub readability: ReadabilityOptions,
}

impl Default for GenerateOptions {
  fn default() -> Self {
    Self {
      function_comments: FunctionComments::None,
      use_definition_lines: true,
      naming_mode: NamingMode::Heuristic,
      debug_like_include_function: true,
      indent_width: 2,
      max_line_length: None,
      quote_style: QuoteStyle::PreferDouble,
      number_format: NumberFormat::Decimal,
      readable_strings: true,
      table_style: TableStyle::Balanced,
      table_align_eq: true,
      table_align_eq_max_spaces: 8,
      table_drop_index_keys: false,
      table_align_width: None,
      table_align_string_width: 16,
      table_align_cells: TableCellAlign::Auto,
      readability: ReadabilityOptions::default(),
    }
  }
}
