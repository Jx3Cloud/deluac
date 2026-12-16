use crate::args::Format;
use anyhow::{Context, Result};
use deluac_core::{listing, Chunk, Function, Prototype};
use deluac_decompiler::source::{StringDecoder, StringEncoding};
use serde_json::{json, Value};
use std::io::Write;

pub fn select(chunk: &Chunk, id: usize) -> Result<Prototype<'_>> {
  chunk
    .prototypes()
    .nth(id)
    .with_context(|| format!("no such prototype: {id}"))
}

pub fn disassemble(chunk: &Chunk, id: Option<usize>, line: Option<u64>) -> Result<Vec<u8>> {
  let mut out = Vec::new();
  if let Some(id) = id {
    let proto = select(chunk, id)?;
    listing::list_function(
      proto.function,
      &format!("proto#{id}"),
      chunk.layout,
      &mut out,
    )?;
  } else {
    listing::listing(chunk, line, &mut out)?;
  }
  Ok(out)
}

fn string(raw: &[u8], decoder: &StringDecoder) -> String {
  let bytes = raw.strip_suffix(&[0]).unwrap_or(raw);
  decoder
    .readable(bytes)
    .map(|s| s.into_owned())
    .unwrap_or_else(|| listing::quoted(raw))
}

pub fn stats(id: usize, f: &Function) -> String {
  format!(
    "proto#{id} lines={}..{} params={} locals={} upvalues={} instrs={} children={}",
    f.first_line,
    f.last_line,
    f.signature[1],
    f.locals.len(),
    f.signature[0],
    f.code.len(),
    f.children.len()
  )
}

pub fn list(
  chunk: &Chunk,
  format: Format,
  codec: StringEncoding,
  out: &mut impl Write,
) -> Result<()> {
  if format == Format::Text {
    writeln!(out, "id\tparent\tlines\tinstrs\tchildren\tname")?;
    for proto in chunk.prototypes() {
      let f = proto.function;
      let parent = proto
        .parent
        .map_or_else(|| "-".to_owned(), |i| i.to_string());
      writeln!(
        out,
        "{}\t{parent}\t{}..{}\t{}\t{}\t{}proto#{}",
        proto.id,
        f.first_line,
        f.last_line,
        f.code.len(),
        f.children.len(),
        "  ".repeat(proto.depth),
        proto.id
      )?;
    }
  } else {
    let decoder = StringDecoder::new(&chunk.main, codec);
    let mut protos: Vec<Value> = Vec::new();
    for proto in chunk.prototypes() {
      let f = proto.function;
      if let Some(parent) = proto.parent {
        protos[parent]["children"]
          .as_array_mut()
          .unwrap()
          .push(json!(proto.id));
      }
      let strings: Vec<_> = f
        .constants
        .iter()
        .filter_map(|k| k.as_string())
        .map(|s| string(s, &decoder))
        .collect();
      protos.push(json!({
        "id": proto.id,
        "parent": proto.parent,
        "depth": proto.depth,
        "lineStart": f.first_line,
        "lineEnd": f.last_line,
        "params": f.signature[1],
        "isVararg": f.signature[2] != 0,
        "upvalues": f.signature[0],
        "instrs": f.code.len(),
        "children": [],
        "strings": strings,
      }));
    }
    writeln!(
      out,
      "{}",
      json!({
        "dialect": format!("lua{}", chunk.version()),
        "source": (!chunk.main.source.is_empty()).then(|| string(&chunk.main.source, &decoder)),
        "protos": protos,
      })
    )?;
  }
  Ok(())
}
