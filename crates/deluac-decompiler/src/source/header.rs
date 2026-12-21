//! A declaration-only subset of Lua stubs. No Lua parser or runtime is needed.
use crate::dialect::valid_identifier;
use std::{collections::HashMap, str::FromStr};

/// Optional API declarations for heuristic naming at readable optimization.
/// Parse once and reuse across chunks. An empty header leaves naming unchanged.
///
/// ```
/// use deluac_decompiler::source::Header;
/// let mut header: Header = "---@type Reader\ninput = nil".parse()?;
/// header.extend("---@return string line\nfunction Reader:read(limit) end")?;
/// # Ok::<(), deluac_decompiler::source::HeaderError>(())
/// ```
#[derive(Clone, Debug, Default)]
pub struct Header {
  pub(crate) globals: HashMap<String, String>,
  pub(crate) functions: HashMap<String, Signature>,
}

/// Line numbers start at one in the declaration text being parsed.
#[derive(Debug, thiserror::Error)]
#[error("header line {line}: {message}")]
pub struct HeaderError {
  pub line: usize,
  pub message: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Role {
  pub name: Option<String>,
  pub ty: Option<String>,
}

/// Both the built-in roles and external declarations follow Lua's argument
/// and result order. Built-ins can borrow static slices without allocating.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Signature<Roles = Vec<Role>> {
  pub inputs: Roles,
  pub results: Roles,
}

impl FromStr for Header {
  type Err = HeaderError;

  fn from_str(text: &str) -> Result<Self, Self::Err> {
    let mut header = Self::default();
    header.extend(text)?;
    Ok(header)
  }
}

impl Header {
  pub fn is_empty(&self) -> bool {
    self.globals.is_empty() && self.functions.is_empty()
  }

  pub(crate) fn method(&self, owner: &str, method: &str) -> Option<(&str, &Signature)> {
    let (key, signature) = self.functions.get_key_value(&format!("{owner}:{method}"))?;
    Some((key.split_once(':')?.0, signature))
  }

  /// Add another UTF-8 declaration file. A malformed or conflicting declaration
  /// leaves the previous header intact. Identical declarations can be repeated.
  pub fn extend(&mut self, text: &str) -> Result<(), HeaderError> {
    let mut parser = Parser::default();
    for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
      let line = line.trim();
      if line.is_empty() || line.starts_with("--") && !line.starts_with("---@") {
        continue;
      }
      parser.line(self, line).map_err(|message| HeaderError {
        line: i + 1,
        message,
      })?;
    }
    if parser.needs_end || !parser.pending.is_empty() {
      return Err(HeaderError {
        line: text.lines().count(),
        message: if parser.needs_end {
          "expected 'end' after function declaration"
        } else {
          "annotation without a declaration"
        },
      });
    }
    self.globals.extend(parser.added.globals);
    self.functions.extend(parser.added.functions);
    Ok(())
  }
}

#[derive(Default)]
struct Parser {
  added: Header,
  pending: Annotations,
  needs_end: bool,
}

#[derive(Default)]
struct Annotations {
  receiver: Option<String>,
  params: HashMap<String, String>,
  results: Vec<Role>,
}

type Parsed<T> = Result<T, &'static str>;

fn path(name: &str) -> bool {
  name.split('.').all(valid_identifier)
}

fn type_name(name: &str) -> Parsed<String> {
  let base = name.strip_suffix('?').unwrap_or(name);
  if path(base) || matches!(base, "nil" | "function") {
    Ok(base.into())
  } else {
    Err("expected a simple or dotted type name")
  }
}

fn role_name(name: &str) -> Parsed<Option<String>> {
  match name {
    "_" => Ok(None),
    "_ENV" | "goto" => Err("reserved binding name"),
    _ if valid_identifier(name) => Ok(Some(name.into())),
    _ => Err("expected a Lua identifier"),
  }
}

fn insert<T: PartialEq>(
  existing: &HashMap<String, T>,
  added: &mut HashMap<String, T>,
  key: &str,
  value: T,
) -> Parsed<()> {
  if added
    .get(key)
    .or_else(|| existing.get(key))
    .is_some_and(|prior| *prior != value)
  {
    return Err("conflicting declarations for the same symbol");
  }
  added.insert(key.into(), value);
  Ok(())
}

impl Parser {
  fn line(&mut self, existing: &Header, line: &str) -> Parsed<()> {
    if let Some(annotation) = line.strip_prefix("---@") {
      if self.needs_end {
        return Err("expected 'end' before annotation");
      }
      return self.pending.annotation(annotation);
    }
    let line = line.split_once("--").map_or(line, |(code, _)| code);
    let line = line.trim_end().trim_end_matches(';').trim_end();
    if self.needs_end {
      if line != "end" {
        return Err("function bodies must be empty");
      }
      self.needs_end = false;
    } else if let Some(decl) = line
      .strip_prefix("function")
      .and_then(|s| s.strip_prefix(char::is_whitespace))
    {
      let (name, tail) = decl
        .split_once('(')
        .ok_or("expected a function parameter list")?;
      let name = name.trim();
      if !name.split_once(':').map_or_else(
        || path(name),
        |(owner, method)| path(owner) && valid_identifier(method),
      ) {
        return Err("expected a function, dotted function or method name");
      }
      let (params, end) = tail.split_once(')').ok_or("expected ')'")?;
      self.needs_end = match end.trim() {
        "end" => false,
        "" => true,
        _ => return Err("function bodies must be empty"),
      };
      let signature = std::mem::take(&mut self.pending).function(params.trim())?;
      insert(
        &existing.functions,
        &mut self.added.functions,
        name,
        signature,
      )?;
    } else {
      let decl = line.strip_prefix("local ").unwrap_or(line);
      let (name, value) = decl.split_once('=').ok_or("expected a declaration")?;
      let name = name.trim();
      if !path(name) || !matches!(value.trim(), "nil" | "{}") {
        return Err("expected a name assigned nil or an empty table");
      }
      if !self.pending.params.is_empty() || !self.pending.results.is_empty() {
        return Err("parameter and return annotations require a function");
      }
      if let Some(ty) = self.pending.receiver.take() {
        insert(&existing.globals, &mut self.added.globals, name, ty)?;
      } else if value.trim() != "{}" {
        return Err("missing type annotation");
      }
    }
    Ok(())
  }
}

impl Annotations {
  fn is_empty(&self) -> bool {
    self.receiver.is_none() && self.params.is_empty() && self.results.is_empty()
  }

  fn annotation(&mut self, line: &str) -> Parsed<()> {
    let line = line.split_once('#').map_or(line, |(code, _)| code);
    let (kind, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let rest = rest.trim();
    match kind {
      "meta" => {}
      "class" | "type" => {
        if !self.is_empty() {
          return Err("unexpected type annotation");
        }
        self.receiver = Some(type_name(rest)?);
      }
      "param" => {
        let (name, ty) = rest
          .split_once(char::is_whitespace)
          .ok_or("expected a parameter name and type")?;
        let name = name.trim_end_matches('?');
        role_name(name)?;
        if self
          .params
          .insert(name.into(), type_name(ty.trim())?)
          .is_some()
        {
          return Err("duplicate parameter annotation");
        }
      }
      "return" => {
        for value in rest.split(',') {
          let mut words = value.split_whitespace();
          let ty = type_name(words.next().ok_or("expected a return type")?)?;
          let name = words.next().map(role_name).transpose()?.flatten();
          if words.next().is_some() {
            return Err("expected a return type and optional result name");
          }
          self.results.push(Role { name, ty: Some(ty) });
        }
      }
      _ => return Err("unsupported header annotation"),
    }
    Ok(())
  }

  fn function(mut self, list: &str) -> Parsed<Signature> {
    if self.receiver.is_some() {
      return Err("class and type annotations require a binding");
    }
    let mut inputs = Vec::new();
    if !list.is_empty() {
      let mut params = list.split(',').map(str::trim).peekable();
      while let Some(param) = params.next() {
        if param == "..." && params.peek().is_none() {
          break;
        }
        let name = role_name(param)?;
        if name.is_some() && inputs.iter().any(|r: &Role| r.name == name) {
          return Err("duplicate parameter name");
        }
        inputs.push(Role {
          name,
          ty: self.params.remove(param),
        });
      }
    }
    if !self.params.is_empty() {
      return Err("annotation names an unknown parameter");
    }
    Ok(Signature {
      inputs,
      results: self.results,
    })
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn declarations_keep_unnamed_positions_and_optional_types() {
    let header: Header = "\u{feff}---@meta\r\n\
      ---@class api.Stream\n\
      local Stream = {}\n\
      ---@type api.Stream\n\
      app.stream = nil -- active stream\n\
      ---@param source? api.Stream? # defaults to the current stream\n\
      ---@return integer, string? message\n\
      ---@return api.Stream nextStream\n\
      function api.parse(source, _, flags, ...)\n\
      -- declaration only\n\
      end;--stub\n"
      .parse()
      .unwrap();
    assert_eq!(header.globals["app.stream"], "api.Stream");
    let signature = &header.functions["api.parse"];
    assert_eq!(signature.inputs.len(), 3);
    assert_eq!(signature.inputs[0].ty.as_deref(), Some("api.Stream"));
    assert!(signature.inputs[1].name.is_none());
    assert_eq!(signature.inputs[2].name.as_deref(), Some("flags"));
    assert!(signature.results[0].name.is_none());
    assert_eq!(signature.results[1].name.as_deref(), Some("message"));
    assert_eq!(signature.results[2].ty.as_deref(), Some("api.Stream"));
  }

  #[test]
  fn a_conflicting_file_does_not_partially_change_the_header() {
    let decl = "function output.write(text) end";
    let mut header: Header = decl.parse().unwrap();
    header.extend(decl).unwrap();
    let err = header
      .extend("---@type A\na = nil\nfunction output.write(data) end")
      .unwrap_err();
    assert_eq!(err.line, 3);
    assert!(header.globals.is_empty());
    assert_eq!(
      header.functions["output.write"].inputs[0].name.as_deref(),
      Some("text")
    );
  }

  #[test]
  fn reject_code_incomplete_stubs_and_ambiguous_annotations() {
    for text in [
      "load('')()",
      "---@type Widget\na = new()",
      "function a() return 1 end",
      "function a()\n print(1)\nend",
      "function a()",
      "function a.b:c:d() end",
      "function a(x,x) end",
      "function a(..., x) end",
      "function bad(_) end\n---@type Bad",
      "---@return integer end\nfunction a() end",
      "---@return number _ENV\nfunction a() end",
      "---@param missing integer\nfunction a(x) end",
      "---@return string name",
      "---@typo Reader\na = nil",
    ] {
      assert!(text.parse::<Header>().is_err(), "{text}");
    }
  }
}
