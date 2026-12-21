//! Standalone wasm32 interface. Each instance owns a single exchange buffer.
//! The host fills it, calls one synchronous operation, then copies the result
//! before the next call. No host-supplied address is ever dereferenced.
use crate::source::{
  self, FunctionComments, NamingMode, NumberFormat, QuoteStyle, TableCellAlign, TableStyle,
};
use crate::{listing, Chunk, LuaVersion, OptimizationLevel, SourceOptions};
use serde_json::{json, Map, Value};
use std::cell::RefCell;

thread_local! {
  static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub extern "C" fn deluac_input(len: usize) -> *mut u8 {
  BUFFER.with_borrow_mut(|buffer| {
    buffer.resize(len, 0);
    buffer.as_mut_ptr()
  })
}

#[no_mangle]
pub extern "C" fn deluac_output() -> *const u8 {
  BUFFER.with_borrow(|buffer| buffer.as_ptr())
}

// A Vec<u8> on wasm32 fits in a signed i32. Negative lengths denote UTF-8 errors.
fn exchange(operation: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>) -> i32 {
  BUFFER.with_borrow_mut(|buffer| match operation(buffer) {
    Ok(bytes) => {
      *buffer = bytes;
      buffer.len() as i32
    }
    Err(error) => {
      *buffer = error.into_bytes();
      -(buffer.len() as i32)
    }
  })
}

fn message(error: impl std::fmt::Display) -> String {
  error.to_string()
}

#[no_mangle]
pub extern "C" fn deluac_detect_dialect() -> i32 {
  exchange(|input| {
    let version = LuaVersion::detect(input).map_err(message)?;
    Ok(format!("lua{version}").into_bytes())
  })
}

#[no_mangle]
pub extern "C" fn deluac_supported_dialects() -> i32 {
  exchange(|_| {
    let dialects: Vec<_> = LuaVersion::ENABLED
      .iter()
      .filter(|&&version| crate::decompiler::supports(version))
      .map(|version| format!("lua{version}"))
      .collect();
    serde_json::to_vec(&dialects).map_err(message)
  })
}

#[no_mangle]
pub extern "C" fn deluac_disassemble() -> i32 {
  exchange(|input| {
    let chunk = Chunk::decode(input).map_err(message)?;
    let mut out = Vec::new();
    listing::listing(&chunk, None, &mut out).map_err(message)?;
    Ok(out)
  })
}

fn prototypes(chunk: &Chunk) -> Vec<Value> {
  chunk
    .prototypes()
    .map(|p| {
      let f = p.function;
      json!({
        "id": p.id,
        "parent": p.parent,
        "depth": p.depth,
        "lineStart": f.first_line,
        "lineEnd": f.last_line,
        "params": f.signature[1],
        "isVararg": f.signature[2] != 0,
        "upvalues": f.signature[0],
        "instrs": f.code.len(),
      })
    })
    .collect()
}

#[no_mangle]
pub extern "C" fn deluac_list_protos() -> i32 {
  exchange(|input| {
    let chunk = Chunk::decode(input).map_err(message)?;
    serde_json::to_vec(&prototypes(&chunk)).map_err(message)
  })
}

#[no_mangle]
pub extern "C" fn deluac_decompile(options_len: usize) -> i32 {
  exchange(|input| render(input, options_len, false))
}

#[no_mangle]
pub extern "C" fn deluac_decompile_with_meta(options_len: usize) -> i32 {
  exchange(|input| render(input, options_len, true))
}

// Only the small options prefix is JSON. Bytecode and ordinary source stay binary.
fn render(input: &[u8], options_len: usize, meta: bool) -> Result<Vec<u8>, String> {
  let (options, bytecode) = input
    .split_at_checked(options_len)
    .ok_or("truncated options")?;
  let request = Request::parse(options)?;
  let mut chunk = Chunk::decode(bytecode).map_err(message)?;
  if request.ignore_debug {
    chunk.strip_debug();
  }
  let mut out = Vec::new();
  source::render_prototype_with_header(
    &chunk,
    request.proto,
    &mut out,
    &request.source,
    &request.header,
  )
  .map_err(message)?;
  if !meta {
    return Ok(out);
  }
  let source = String::from_utf8(out).map_err(message)?;
  let result = json!({
    "dialect": format!("lua{}", chunk.version()),
    "source": source,
    "protos": prototypes(&chunk),
  });
  serde_json::to_vec(&result).map_err(message)
}

#[derive(Default)]
struct Request {
  source: SourceOptions,
  header: source::Header,
  proto: usize,
  ignore_debug: bool,
}

impl Request {
  fn parse(bytes: &[u8]) -> Result<Self, String> {
    let mut request = Self::default();
    if bytes.is_empty() {
      return Ok(request);
    }
    let values: Map<String, Value> = serde_json::from_slice(bytes).map_err(message)?;
    let g = &mut request.source.generate;
    for (name, value) in values {
      let invalid = || format!("invalid value for {name}");
      let boolean = || value.as_bool().ok_or_else(invalid);
      let text = || value.as_str().ok_or_else(invalid);
      let number = || {
        value
          .as_u64()
          .and_then(|n| usize::try_from(n).ok())
          .ok_or_else(invalid)
      };
      let width = || number().and_then(|n| if n > 0 { Ok(Some(n)) } else { Err(invalid()) });
      match name.as_str() {
        "proto" => request.proto = number()?,
        "ignoreDebug" => request.ignore_debug = boolean()?,
        "header" => request.header.extend(text()?).map_err(message)?,
        "stringEncoding" => request.source.encoding.strings = text()?.parse().map_err(message)?,
        "outputEncoding" => request.source.encoding.output = text()?.parse().map_err(message)?,
        "optLevel" => {
          request.source.optimization = match number()? {
            0 => OptimizationLevel::Roundtrip,
            3 => OptimizationLevel::Readable,
            _ => return Err(invalid()),
          }
        }
        "comment" => {
          g.function_comments = match text()? {
            "none" => FunctionComments::None,
            "minimal" => FunctionComments::Lines,
            "full" => FunctionComments::Full,
            _ => return Err(invalid()),
          }
        }
        "namingMode" => {
          g.naming_mode = match text()? {
            "heuristic" => NamingMode::Heuristic,
            "simple" => NamingMode::Simple,
            "debug-like" => NamingMode::DebugLike,
            _ => return Err(invalid()),
          }
        }
        "debugLikeIncludeFunction" => g.debug_like_include_function = boolean()?,
        "indentWidth" => g.indent_width = number()?,
        "maxLineLength" => g.max_line_length = width()?,
        "quoteStyle" => {
          g.quote_style = match text()? {
            "prefer-double" => QuoteStyle::PreferDouble,
            "prefer-single" => QuoteStyle::PreferSingle,
            "min-escape" => QuoteStyle::MinEscape,
            _ => return Err(invalid()),
          }
        }
        "readableStrings" => g.readable_strings = boolean()?,
        "numberFormat" => {
          g.number_format = match text()? {
            "decimal" => NumberFormat::Decimal,
            "hex" => NumberFormat::Hex,
            _ => return Err(invalid()),
          }
        }
        "tableStyle" => {
          g.table_style = match text()? {
            "compact" => TableStyle::Compact,
            "balanced" => TableStyle::Balanced,
            "aligned" => TableStyle::Aligned,
            "expanded" => TableStyle::Expanded,
            _ => return Err(invalid()),
          }
        }
        "tableAlignCells" => {
          g.table_align_cells = match text()? {
            "auto" => TableCellAlign::Auto,
            "left" => TableCellAlign::Left,
            "right" => TableCellAlign::Right,
            _ => return Err(invalid()),
          }
        }
        "tableAlignEq" => g.table_align_eq = boolean()?,
        "tableAlignEqMaxSpaces" => g.table_align_eq_max_spaces = number()?,
        "tableDropIndexKeys" => g.table_drop_index_keys = boolean()?,
        "tableAlignWidth" => g.table_align_width = width()?,
        "tableAlignStringWidth" => g.table_align_string_width = number()?,
        "returnInlineMaxComplexity" => g.readability.return_inline_max_complexity = Some(number()?),
        "indexInlineMaxComplexity" => g.readability.index_inline_max_complexity = Some(number()?),
        "argsInlineMaxComplexity" => g.readability.args_inline_max_complexity = Some(number()?),
        "accessBaseInlineMaxComplexity" => {
          g.readability.access_base_inline_max_complexity = Some(number()?)
        }
        _ => return Err(format!("unknown option {name}")),
      }
    }
    g.use_definition_lines = !request.ignore_debug;
    Ok(request)
  }
}
