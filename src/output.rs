use crate::args::{Args, Comment, Format, Mode, Settings};
use crate::compiler::{missing_compiler, Compilers};
use crate::{input, prototypes};
use anyhow::{ensure, Context, Result};
use deluac_core::{Chunk, Function};
use deluac_decompiler::source::{
  render_prototype_with_header, write_unverified_header, write_verified_source,
};
use serde_json::json;
use std::{
  io::{self, BufWriter, Write},
  path::Path,
  process::ExitCode,
};

/// A failed render must never truncate the input or an existing destination.
pub fn write(
  args: &Args,
  emit: impl FnOnce(&mut dyn Write) -> Result<ExitCode>,
) -> Result<ExitCode> {
  if let Some(dest) = args.output.as_deref().filter(|p| !input::stdin(p)) {
    if dest.try_exists()? {
      ensure!(
        dest.is_file(),
        "expected a regular output file or - for stdout"
      );
      let target = dest.canonicalize()?;
      if !input::stdin(args.input()) {
        ensure!(
          target != args.input().canonicalize()?,
          "output must differ from input"
        );
      }
      for header in &args.style.header {
        ensure!(
          target != header.canonicalize()?,
          "output must differ from header {}",
          header.display()
        );
      }
    }
    let root = (args.roundtrip && !input::stdin(args.input()) && args.input().is_dir())
      .then(|| args.input().canonicalize())
      .transpose()?;
    let parent = crate::tree::output_parent(dest, root.as_deref())?;
    let mut temp =
      tempfile::NamedTempFile::new_in(parent).with_context(|| dest.display().to_string())?;
    let status = {
      let mut writer = BufWriter::new(temp.as_file_mut());
      let status = emit(&mut writer)?;
      writer.flush()?;
      status
    };
    // A completed verification report is useful even when a comparison
    // failed. A diagnostic listing must never replace recovered source.
    if status != ExitCode::SUCCESS && !args.roundtrip {
      if let Err(error) = temp.persist_noclobber(dest) {
        if error.error.kind() != io::ErrorKind::AlreadyExists {
          return Err(error).with_context(|| format!("write {}", dest.display()));
        }
        eprintln!(
          "Could not reconstruct Lua. Kept existing file {}",
          dest.display()
        );
      }
    } else {
      temp
        .persist(dest)
        .with_context(|| format!("write {}", dest.display()))?;
    }
    Ok(status)
  } else {
    let mut writer = BufWriter::new(io::stdout().lock());
    let status = emit(&mut writer)?;
    writer.flush()?;
    Ok(status)
  }
}

pub fn source(
  args: &Args,
  settings: &Settings,
  chunk: &Chunk,
  path: &Path,
  compilers: &Compilers,
) -> Result<Vec<u8>> {
  let options = &settings.source;
  let id = args.proto.unwrap_or(0);
  let render =
    |out: &mut Vec<u8>| render_prototype_with_header(chunk, id, out, options, &settings.header);
  let mut out = Vec::new();
  if settings.comment == Comment::Full && id == 0 {
    writeln!(out, "-- {}", prototypes::stats(0, &chunk.main))?;
  } else if id != 0 && settings.comment != Comment::None {
    writeln!(out, "-- proto#{id} Lua {}", chunk.version())?;
  }
  if id != 0 || settings.comment == Comment::None && !args.solve {
    render(&mut out)?;
    return Ok(out);
  }
  let Some(compiler) = compilers.for_chunk(chunk)? else {
    ensure!(!args.solve, "{}", missing_compiler(chunk.version()));
    write_unverified_header(chunk, options.optimization, &mut out)?;
    render(&mut out)?;
    return Ok(out);
  };
  let (body, compiled) = if args.solve {
    let result = compiler.solve(chunk, options, path)?;
    (result.source, Some(result.compiled))
  } else {
    let mut body = Vec::new();
    render(&mut body)?;
    let compiled = compiler.compile(&body, path).ok();
    (body, compiled)
  };
  if settings.comment == Comment::None {
    return Ok(body);
  }
  write_verified_source(
    chunk,
    &body,
    compiled.as_ref(),
    compiler.label(),
    options.optimization,
    &mut out,
  )?;
  Ok(out)
}

pub fn single(
  args: &Args,
  settings: &Settings,
  compilers: &Compilers,
  mut out: &mut dyn Write,
) -> Result<ExitCode> {
  let start = std::time::Instant::now();
  let mut chunk = input::chunk(&input::read(args.input())?, args, settings, compilers)?;
  if settings.ignore_debug && (args.list_protos || args.disassemble) {
    // Definition ranges are also used to distinguish Lua 5.5 vararg layouts.
    // Only erase them when this chunk is exclusively used for a listing.
    fn clear_ranges(f: &mut Function) {
      f.first_line = 0;
      f.last_line = 0;
      for child in &mut f.children {
        clear_ranges(child);
      }
    }
    clear_ranges(&mut chunk.main);
  }
  if let Some(id) = args.proto {
    prototypes::select(&chunk, id)?;
  }
  if args.list_protos {
    prototypes::list(&chunk, args.format, args.string_encoding, &mut out)?;
    return Ok(ExitCode::SUCCESS);
  }
  if args.debug.active() {
    return crate::debug::run(args, settings, &chunk, start, &mut out);
  }
  let (kind, bytes) = if args.disassemble || args.line.is_some() {
    (
      "disassembly",
      prototypes::disassemble(&chunk, args.proto, args.line)?,
    )
  } else {
    match source(args, settings, &chunk, args.input(), compilers) {
      Ok(source) => ("source", source),
      Err(error)
        if settings.generate == Mode::Permissive
          && !args.solve
          && error.is::<deluac_decompiler::Error>() =>
      {
        let mut text = format!("-- Cannot reconstruct Lua: {error:#}\n").into_bytes();
        let listing = prototypes::disassemble(&chunk, args.proto, None).map_err(|_| error)?;
        text.extend(listing);
        ("diagnostic-pseudocode", text)
      }
      Err(error) => return Err(error),
    }
  };
  let failed = kind == "diagnostic-pseudocode";
  if args.format == Format::Json {
    let failed_ids = if failed {
      vec![args.proto.unwrap_or(0)]
    } else {
      vec![]
    };
    writeln!(
      out,
      "{}",
      json!({
        "dialect": format!("lua{}", chunk.version()),
        "kind": kind,
        "protoId": args.proto,
        "protoCount": chunk.prototypes().count(),
        "failedProtos": failed_ids,
        "source": std::str::from_utf8(&bytes)?,
      })
    )?;
  } else {
    out.write_all(&bytes)?;
  }
  Ok(if failed {
    ExitCode::from(2)
  } else {
    ExitCode::SUCCESS
  })
}
