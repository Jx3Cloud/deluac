use crate::bytecode::{wire_instructions, Argument};
use crate::func::{Chunk, Constant, Function, Layout, UpvalueBinding};
use crate::{Error, Result};
use std::io::Write;

pub fn quoted(bytes: &[u8]) -> String {
  let bytes = bytes.strip_suffix(&[0]).unwrap_or(bytes);
  quote_chars(bytes.iter().copied().map(char::from), false, '"')
}

pub fn quoted_text(text: &str) -> String {
  quote_chars(text.chars(), true, '"')
}

pub fn matches_quoted_bytes(bytes: &[u8], literal: &[u8]) -> bool {
  // Quote the original byte sequence as Lua sees it, leaving high bytes raw.
  // Each input byte maps to its own char so it can be recovered after quoting.
  let delimiter = match literal.first() {
    Some(b'\'') => '\'',
    Some(b'"') => '"',
    _ => return false,
  };
  quote_chars(bytes.iter().copied().map(char::from), true, delimiter)
    .chars()
    .map(|c| c as u8)
    .eq(literal.iter().copied())
}

fn quote_chars(chars: impl Iterator<Item = char>, unicode: bool, delimiter: char) -> String {
  let mut out = String::from(delimiter);
  for c in chars {
    match c {
      '\x07' => out.push_str(r"\a"),
      '\x08' => out.push_str(r"\b"),
      '\t' => out.push_str(r"\t"),
      '\n' => out.push_str(r"\n"),
      '\x0b' => out.push_str(r"\v"),
      '\x0c' => out.push_str(r"\f"),
      '\r' => out.push_str(r"\r"),
      _ if c == delimiter || c == '\\' => {
        out.push('\\');
        out.push(c);
      }
      c if c.is_ascii_control() || (!unicode && !c.is_ascii()) => {
        use std::fmt::Write;
        write!(out, "\\{:03}", u32::from(c)).unwrap();
      }
      _ => out.push(c),
    }
  }
  out.push(delimiter);
  out
}

pub fn literal(k: &Constant, layout: Layout) -> String {
  match k {
    Constant::Nil => "nil".into(),
    Constant::Bool(b) => b.to_string(),
    Constant::String(s) | Constant::LongString(s) => quoted(s),
    Constant::Integer(n) => n.to_string(),
    Constant::Number(n) if layout.integral => {
      let shift = 64 - 8 * layout.number;
      (((n << shift) as i64) >> shift).to_string()
    }
    // A decimal that round-trips to f32 can denote a different value when
    // the recovered source is parsed by a double-precision Lua VM.
    Constant::Number(n) => {
      let value = if layout.number == 4 {
        f64::from(f32::from_bits(*n as u32))
      } else {
        f64::from_bits(*n)
      };
      // The shortest round-trip float format uses an exponent for extreme
      // magnitudes. Lua also accepts whole numbers without a fractional part.
      let mut text = format!("{value:?}");
      if layout.integer.is_none() && text.ends_with(".0") {
        text.truncate(text.len() - 2);
      }
      text
    }
  }
}

pub fn listing(chunk: &Chunk, line: Option<u64>, out: &mut impl Write) -> Result<()> {
  chunk.version().require_enabled()?;
  writeln!(out, "Lua {} {:?}", chunk.version(), chunk.layout)?;
  let mut found = false;
  fn visit(
    f: &Function,
    id: &str,
    layout: Layout,
    line: Option<u64>,
    found: &mut bool,
    out: &mut impl Write,
  ) -> Result<()> {
    if line.is_none_or(|l| l == f.first_line) {
      *found = true;
      list_function(f, id, layout, out)?;
    }
    for (i, child) in f.children.iter().enumerate() {
      visit(child, &format!("{id}.{i}"), layout, line, found, out)?;
    }
    Ok(())
  }
  visit(&chunk.main, "main", chunk.layout, line, &mut found, out)?;
  if let Some(line) = line.filter(|_| !found) {
    return Err(Error::MissingFunction { line });
  }
  Ok(())
}

/// Disassemble one function without descending into nested closures.
pub fn list_function(f: &Function, id: &str, layout: Layout, out: &mut impl Write) -> Result<()> {
  f.version().require_enabled()?;
  writeln!(
    out,
    "\nfunction {id} {} lines {}..{} params={} upvalues={} vararg={} stack={}",
    quoted(&f.source),
    f.first_line,
    f.last_line,
    f.signature[1],
    f.signature[0],
    f.signature[2],
    f.signature[3]
  )?;
  for (i, k) in f.constants.iter().enumerate() {
    writeln!(out, "  K{i} = {}", literal(k, layout))?;
  }
  if let Some(bindings) = &f.bindings {
    for (i, binding) in bindings.iter().enumerate() {
      let from = match binding {
        UpvalueBinding::Stack(r) => format!("R{r}"),
        UpvalueBinding::Outer(u) => format!("U{u}"),
      };
      let name = f
        .upvalues
        .get(i)
        .map_or_else(String::new, |name| format!(" {}", quoted(name)));
      write!(out, "  U{i} <- {from}{name}")?;
      if let Some(kind) = f.upvalue_kinds.get(i) {
        write!(out, " kind={kind}")?;
      }
      writeln!(out)?;
    }
  } else {
    for (i, name) in f.upvalues.iter().enumerate() {
      writeln!(out, "  U{i} {}", quoted(name))?;
    }
  }
  for (name, start, end) in &f.locals {
    writeln!(out, "  local {} {start}..{end}", quoted(name))?;
  }
  for (pc, word) in wire_instructions(f)
    .map_err(|source| Error::Listing {
      prototype: id.to_owned(),
      source: Box::new(source),
    })?
    .into_iter()
    .enumerate()
  {
    let name = word.opcode.mnemonic();
    if let ("BLOCK", Argument::Immediate(offset)) = (name, word.arguments[0]) {
      writeln!(out, "{pc:6}    BLOCK      {}", offset)?;
      continue;
    }
    let source = f.lines.get(pc).map(u64::to_string).unwrap_or_default();
    write!(out, "{pc:6} [{source}] {name:10}")?;
    for argument in word.arguments {
      match argument {
        Argument::Register(r) => write!(out, " R{r}")?,
        Argument::Constant(k) if name == "EXTRAARG" => write!(out, " {k}")?,
        Argument::Constant(k) => write!(out, " K{k}")?,
        Argument::Upvalue(u) => write!(out, " U{u}")?,
        Argument::Immediate(n) => write!(out, " {n}")?,
        Argument::Signed(n) => write!(out, " {n}")?,
        Argument::Flag(true) => write!(out, " k")?,
        Argument::Flag(false) => {}
        Argument::Prototype(i) => write!(out, " {id}.{i}")?,
        Argument::Offset(distance) => write!(out, " -> {}", pc as isize + 1 + distance)?,
        Argument::CloseFrom(r) => write!(out, " close R{r}")?,
        Argument::Unused(_) => {}
      }
    }
    writeln!(out)?;
  }
  Ok(())
}
