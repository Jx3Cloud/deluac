use super::{GenerateOptions, QuoteStyle};
use crate::func::Function;
use crate::listing::{matches_quoted_bytes, quoted_text};
use crate::{Error, Result};
use encoding_rs::{Encoding, GB18030, UTF_8};
use std::borrow::Cow;
use std::io::Write;
use std::str::FromStr;

/// The encoding used to interpret existing Lua string bytes for display.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StringEncoding {
  #[default]
  Auto,
  Utf8,
  Gb18030,
  Named(&'static Encoding),
}

impl FromStr for StringEncoding {
  type Err = Error;

  fn from_str(label: &str) -> Result<Self> {
    if label.eq_ignore_ascii_case("auto") {
      return Ok(Self::Auto);
    }
    let codec = lookup(label)?;
    Ok(if codec == UTF_8 {
      Self::Utf8
    } else if codec == GB18030 {
      Self::Gb18030
    } else {
      Self::Named(codec)
    })
  }
}

/// The encoding of the reconstructed Lua source file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OutputEncoding(&'static Encoding);

impl Default for OutputEncoding {
  fn default() -> Self {
    Self::Utf8
  }
}

impl FromStr for OutputEncoding {
  type Err = Error;

  fn from_str(label: &str) -> Result<Self> {
    let codec = lookup(label)?;
    if !codec.is_ascii_compatible() {
      return Err(Error::IncompatibleEncoding(codec.name()));
    }
    Ok(Self(codec))
  }
}

fn lookup(label: &str) -> Result<&'static Encoding> {
  Encoding::for_label_no_replacement(label.as_bytes())
    .ok_or_else(|| Error::UnknownEncoding(label.to_owned()))
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct EncodingOptions {
  pub strings: StringEncoding,
  pub output: OutputEncoding,
}

impl OutputEncoding {
  #[allow(non_upper_case_globals)]
  pub const Utf8: Self = Self(UTF_8);
  #[allow(non_upper_case_globals)]
  pub const Gb18030: Self = Self(GB18030);

  fn encode(self, text: &str) -> Option<Cow<'_, [u8]>> {
    let (bytes, _, replaced) = self.0.encode(text);
    (!replaced).then_some(bytes)
  }

  fn quote(self, text: &str, bytes: &[u8], style: QuoteStyle) -> Option<String> {
    let literal = style_quote(quoted_text(text), style);
    if self == Self::Utf8 {
      return (text.as_bytes() == bytes).then_some(literal);
    }
    self
      .encode(&literal)
      .is_some_and(|encoded| matches_quoted_bytes(bytes, &encoded))
      .then_some(literal)
  }

  pub(crate) fn write(self, out: &mut impl Write, text: &str) -> Result<()> {
    let bytes = self
      .encode(text)
      .ok_or(Error::UnrepresentableSource(self.0.name()))?;
    Ok(out.write_all(&bytes)?)
  }
}

// Change the delimiter before encoding. A trail byte in a legacy codec can
// look like a backslash, so validate the finished literal against Lua's bytes.
fn style_quote(double: String, style: QuoteStyle) -> String {
  let single = match style {
    QuoteStyle::PreferDouble => false,
    QuoteStyle::PreferSingle => true,
    QuoteStyle::MinEscape => double.matches('"').count() > double.matches('\'').count() + 2,
  };
  if !single {
    return double;
  }
  let mut out = String::with_capacity(double.len());
  out.push('\'');
  let mut chars = double[1..double.len() - 1].chars();
  while let Some(c) = chars.next() {
    match c {
      '\\' => {
        let escaped = chars.next().expect("complete Lua escape");
        if escaped != '"' {
          out.push('\\');
        }
        out.push(escaped);
      }
      '\'' => out.push_str("\\'"),
      _ => out.push(c),
    }
  }
  out.push('\'');
  out
}

fn decode<'a>(codec: &'static Encoding, bytes: &'a [u8]) -> Option<Cow<'a, str>> {
  codec
    .decode_without_bom_handling_and_without_replacement(bytes)
    .filter(|s| readable_text(s))
}

fn readable_text(text: &str) -> bool {
  text
    .chars()
    .all(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r'))
}

/// A valid Unicode filename can also represent legacy bytes read as UTF-8.
/// Callers should use this spelling only when a real file or index entry matches it.
pub fn legacy_path_alternative(path: &str) -> Option<Cow<'_, str>> {
  if path.is_ascii() {
    return None;
  }
  decode(GB18030, path.as_bytes()).filter(|legacy| legacy != path)
}

// Only unambiguous printable strings vote on the interpretation of ambiguous ones.
fn infer(f: &Function) -> (&'static Encoding, &'static Encoding) {
  fn count(f: &Function, utf8: &mut usize, gb18030: &mut usize) {
    for k in &f.constants {
      let Some(raw) = k.as_string() else { continue };
      let bytes = raw.strip_suffix(&[0]).unwrap_or(raw);
      if bytes.is_ascii() {
        continue;
      }
      match (
        decode(UTF_8, bytes).is_some(),
        decode(GB18030, bytes).is_some(),
      ) {
        (true, false) => *utf8 += 1,
        (false, true) => *gb18030 += 1,
        _ => {}
      }
    }
    for child in &f.children {
      count(child, utf8, gb18030);
    }
  }
  let (mut utf8, mut gb18030) = (0, 0);
  count(f, &mut utf8, &mut gb18030);
  if gb18030 > utf8 {
    (GB18030, UTF_8)
  } else {
    (UTF_8, GB18030)
  }
}

/// A display codec selected once for a whole prototype tree. In auto mode,
/// unambiguous printable strings decide how to interpret ambiguous bytes.
#[derive(Clone, Copy)]
pub struct StringDecoder {
  preferred: &'static Encoding,
  fallback: Option<&'static Encoding>,
}

impl StringDecoder {
  pub fn new(f: &Function, encoding: StringEncoding) -> Self {
    let (preferred, fallback) = match encoding {
      StringEncoding::Auto => {
        let (preferred, fallback) = infer(f);
        (preferred, Some(fallback))
      }
      StringEncoding::Utf8 => (UTF_8, None),
      StringEncoding::Gb18030 => (GB18030, None),
      StringEncoding::Named(codec) => (codec, None),
    };
    Self {
      preferred,
      fallback,
    }
  }

  /// Decode a string payload without its wire terminator. Return `None`
  /// instead of inserting replacement characters or displaying binary data.
  pub fn readable<'a>(&self, bytes: &'a [u8]) -> Option<Cow<'a, str>> {
    decode(self.preferred, bytes).or_else(|| decode(self.fallback?, bytes))
  }
}

#[derive(Clone, Copy)]
pub(crate) struct RenderOptions<'a> {
  pub generate: GenerateOptions,
  pub header: Option<&'a super::Header>,
  decoder: StringDecoder,
  pub output: OutputEncoding,
}

impl RenderOptions<'_> {
  #[cfg(test)]
  pub fn new(f: &Function, options: EncodingOptions) -> Self {
    Self::resolve(f, options, GenerateOptions::default()).unwrap()
  }

  pub fn resolve(
    f: &Function,
    options: EncodingOptions,
    generate: GenerateOptions,
  ) -> Result<Self> {
    if generate.indent_width > 64 {
      return Err(Error::InvalidIndentWidth);
    }
    Ok(Self {
      generate,
      header: None,
      decoder: StringDecoder::new(f, options.strings),
      output: options.output,
    })
  }

  pub(super) fn string_literal(&self, bytes: &[u8], escaped: String) -> String {
    let escaped = style_quote(escaped, self.generate.quote_style);
    if !self.generate.readable_strings
      || self.decoder.preferred.is_ascii_compatible() && bytes.is_ascii()
    {
      return escaped;
    }
    let text = self.decoder.readable(bytes);
    let Some(text) = text else {
      return escaped;
    };
    if let Some(literal) = self.output.quote(&text, bytes, self.generate.quote_style) {
      return literal;
    }
    let hint = text
      .replace('\t', r"\t")
      .replace('\r', r"\r")
      .replace('\n', r"\n");
    let Some(hint_bytes) = self.output.encode(&hint) else {
      return escaped;
    };
    let mut sep = "=".to_owned();
    // Scan the emitted bytes because a multibyte encoding can use ']' as a trail byte.
    // A partial delimiter at the end can also borrow the next ']'.
    loop {
      let end = format!("]{sep}]");
      if !hint_bytes.windows(end.len()).any(|s| s == end.as_bytes())
        && !hint_bytes.ends_with(&end.as_bytes()[..end.len() - 1])
      {
        break;
      }
      sep.push('=');
    }
    format!("{escaped} --[{sep}[{hint}]{sep}] ")
  }
}
