use crate::args::{Args, Settings};
use crate::compiler::{missing_compiler, Compilers};
use crate::input;
use anyhow::{ensure, Context, Result};
use deluac_core::{Function, LUA};
use deluac_decompiler::inspection::Normalized;
use deluac_decompiler::source::{compare_ir, OptimizationLevel};
use serde_json::{json, Value};
use std::{
  fs::{self, File},
  io::{self, Read, Write},
  path::Path,
  process::ExitCode,
};

#[derive(Default)]
struct Differences {
  signature: usize,
  code: usize,
  boolean_coercions: usize,
  constants: usize,
  children: usize,
  prototypes: Option<Vec<Value>>,
}

impl Differences {
  fn compare(
    &mut self,
    original: &Function,
    recompiled: &Function,
    same_number_model: bool,
    path: &mut Vec<usize>,
  ) {
    let signature_changed = original.signature != recompiled.signature
      || original.bindings != recompiled.bindings
      || original.upvalue_kinds != recompiled.upvalue_kinds;
    let code_changed = original.code != recompiled.code;
    let constants_changed = original.constants != recompiled.constants;
    let children_changed = original.children.len() != recompiled.children.len();
    let boolean_coercion_only = same_number_model
      && !children_changed
      && original.instructions_differ_only_in_boolean_coercion(recompiled);
    self.signature += usize::from(signature_changed);
    self.code += usize::from(code_changed);
    self.boolean_coercions += usize::from(boolean_coercion_only);
    self.constants += usize::from(constants_changed);
    self.children += usize::from(children_changed);
    if let Some(prototypes) = &mut self.prototypes {
      if signature_changed || code_changed || constants_changed || children_changed {
        let id = path
          .iter()
          .fold("main".to_owned(), |id, i| format!("{id}.{i}"));
        let instruction = first_difference(&original.code, &recompiled.code).map(|pc| {
          let word = |code: &[u32]| code.get(pc).map(|word| format!("0x{word:08x}"));
          json!({"pc": pc, "original_word": word(&original.code), "recompiled_word": word(&recompiled.code)})
        });
        let mut detail = json!({
          "prototype": id,
          "original": prototype_shape(original),
          "recompiled": prototype_shape(recompiled),
          "instruction": instruction,
          "constant_index": first_difference(&original.constants, &recompiled.constants),
          "boolean_coercion_only": boolean_coercion_only,
        });
        if let (Some(left), Some(right)) = (&original.bindings, &recompiled.bindings) {
          detail["binding_index"] = json!(first_difference(left, right)
            .into_iter()
            .chain(first_difference(
              &original.upvalue_kinds,
              &recompiled.upvalue_kinds
            ))
            .min());
        }
        prototypes.push(detail);
      }
    }
    for (i, (left, right)) in original
      .children
      .iter()
      .zip(&recompiled.children)
      .enumerate()
    {
      path.push(i);
      self.compare(left, right, same_number_model, path);
      path.pop();
    }
  }

  fn is_empty(&self) -> bool {
    self.signature + self.code + self.constants + self.children == 0
  }
}

fn first_difference<T: Eq>(a: &[T], b: &[T]) -> Option<usize> {
  a.iter()
    .zip(b)
    .position(|(x, y)| x != y)
    .or_else(|| (a.len() != b.len()).then(|| a.len().min(b.len())))
}

fn prototype_shape(f: &Function) -> Value {
  json!({
    "lines": [f.first_line, f.last_line],
    "signature": f.signature,
    "instruction_count": f.code.len(),
    "constant_count": f.constants.len(),
    "child_count": f.children.len(),
  })
}

fn compare(
  compilers: &Compilers,
  path: &Path,
  bytes: &[u8],
  export: Option<&Path>,
  args: &Args,
  settings: &Settings,
) -> Result<Value> {
  let original = input::chunk(bytes, args, settings, compilers).context("read original chunk")?;
  let compiler = compilers
    .for_chunk(&original)?
    .with_context(|| missing_compiler(original.version()))?;
  // Compare against the actual input bytes, including when reading a pipe.
  // Source text has no original binary representation to compare.
  let binary_identical = if args.source.is_some() {
    None
  } else {
    Some(original.encode(original.layout)? == bytes)
  };
  let mut readable = None;
  let (recompiled, solver) = if args.solve {
    let result = compiler
      .solve(&original, &settings.source, path)
      .context("solve Lua source layout")?;
    (
      result.compiled,
      Some(json!({"attempts": result.attempts, "solved": result.solved})),
    )
  } else {
    let mut source = Vec::new();
    {
      let input = Normalized::new(&original, 0, &settings.source).context("normalize Lua chunk")?;
      let structured = input.lift();
      structured
        .render_with_header(&mut source, &settings.header)
        .context("reconstruct Lua source")?;
      if settings.source.optimization == OptimizationLevel::Readable {
        let lines = source.iter().filter(|&&b| b == b'\n').count()
          + usize::from(!source.is_empty() && !source.ends_with(b"\n"));
        readable = Some((structured.statistics(), lines));
      }
    }
    let recompiled = compiler
      .compile(&source, path)
      .context("compile reconstructed Lua source")?;
    (recompiled, None)
  };
  let same_number_model = original.layout.same_number_model(recompiled.layout);
  ensure!(
    original.version() == recompiled.version(),
    "verification compiler produced Lua {}, expected Lua {}",
    recompiled.version(),
    original.version()
  );
  if let Some(target) = export {
    let data = recompiled
      .encode(original.layout)
      .context("encode recompiled chunk in the original layout")?;
    File::create_new(target)
      .with_context(|| target.display().to_string())?
      .write_all(&data)?;
  }
  let mut diff = Differences {
    prototypes: args.roundtrip_details.then(Vec::new),
    ..Default::default()
  };
  diff.compare(
    &original.main,
    &recompiled.main,
    same_number_model,
    &mut Vec::new(),
  );
  let mut row = json!({
    "lua_version": original.version().to_string(),
    "compiler": compiler.label(),
    "binary_identical": binary_identical,
    "unreachable_suffix_only": same_number_model && !diff.is_empty()
      && original.main.differs_only_after_last_reachable_instruction(&recompiled.main),
    "boolean_coercion_only": diff.boolean_coercions != 0 && diff.boolean_coercions == diff.code
      && diff.signature == 0 && diff.constants == 0 && diff.children == 0,
    "reference_layout_only": !diff.is_empty() && original.matches_after_resolving_references(&recompiled),
    "status": if !same_number_model {
      "different_number_model"
    } else if diff.is_empty() {
      "identical"
    } else {
      "different"
    },
    "differences": {
      "signature": diff.signature,
      "instructions": diff.code,
      "constants": diff.constants,
      "child_count": diff.children,
    },
  });
  if let Some(prototypes) = diff.prototypes {
    row["prototype_differences"] = json!(prototypes);
  }
  if let Some(solver) = solver {
    row["solver"] = solver;
  }
  if let Some((stats, lines)) = readable {
    row["block_prototypes"] = json!(stats.block_prototypes);
    row["readability"] = json!({
      "prototypes": stats.prototypes,
      "layout_required": stats.layout_required,
      "layout_retries": stats.layout_retries,
      "assignments": stats.assignments,
      "parallel_assignments": stats.parallel_assignments,
      "branches": stats.branches,
      "discarded_tests": stats.discarded_tests,
      "source_lines": lines,
    });
  }
  if args.compare_ir {
    let result = compare_ir(&original, &recompiled, settings.source.optimization);
    row["ir"] = json!({"indexed_match": result.indexed_match,
      "resolved_match": result.resolved_match, "first_difference": result.first_difference});
  }
  Ok(row)
}

#[derive(Default)]
struct Counts {
  identical: usize,
  different: usize,
  different_number_model: usize,
  binary_different: usize,
  errors: usize,
}

pub fn run(args: &Args, settings: &Settings, out: &mut dyn Write) -> Result<ExitCode> {
  let compiler = Compilers::select(args.luac.as_deref(), args.lua_version)?;
  let input = args.input();
  let stream = input::stdin(input) || args.source.is_some();
  let kind = if stream {
    None
  } else {
    Some(
      fs::symlink_metadata(input)
        .with_context(|| input.display().to_string())?
        .file_type(),
    )
  };
  let directory = kind.is_some_and(|kind| kind.is_dir());
  let root = if directory {
    input
  } else {
    input.parent().unwrap_or(Path::new(""))
  };
  let output = if let Some(dest) = &args.recompiled_dir {
    let source = directory.then(|| root.canonicalize()).transpose()?;
    Some(crate::tree::reserve_output(dest, source.as_deref())?)
  } else {
    None
  };
  let mut paths = vec![(input.to_owned(), kind)];
  let mut counts = Counts::default();
  while let Some((path, kind)) = paths.pop() {
    let name = if input::stdin(&path) {
      Path::new("stdin.luac")
    } else {
      path.strip_prefix(root).unwrap_or(&path)
    };
    let target = output.as_ref().map(|temp| temp.path().join(name));
    if kind.is_some_and(|k| k.is_dir()) {
      if let Some(path) = &target {
        if !name.as_os_str().is_empty() {
          fs::create_dir(path).with_context(|| path.display().to_string())?;
        }
      }
      let mut children = Vec::new();
      for entry in fs::read_dir(&path).with_context(|| path.display().to_string())? {
        let entry = entry?;
        children.push((entry.path(), Some(entry.file_type()?)));
      }
      children.sort_unstable_by(|a, b| b.0.cmp(&a.0));
      paths.extend(children);
      continue;
    }
    let result = (|| {
      let Some(kind) = kind else {
        let bytes = input::read(&path)?;
        return compare(&compiler, name, &bytes, target.as_deref(), args, settings).map(Some);
      };
      ensure!(kind.is_file(), "expected a regular file or directory");
      let mut file = File::open(&path)?;
      let mut bytes = Vec::new();
      (&mut file).take(LUA.len() as u64).read_to_end(&mut bytes)?;
      if bytes != LUA {
        ensure!(directory, "missing Lua signature");
        if let Some(path) = &target {
          let mut copied = File::create_new(path).with_context(|| path.display().to_string())?;
          copied.write_all(&bytes)?;
          io::copy(&mut file, &mut copied)?;
        }
        return Ok(None);
      }
      file.read_to_end(&mut bytes)?;
      compare(&compiler, name, &bytes, target.as_deref(), args, settings).map(Some)
    })();
    let mut row = match result {
      Ok(Some(row)) => {
        match row["status"].as_str() {
          Some("identical") => counts.identical += 1,
          Some("different") => counts.different += 1,
          _ => counts.different_number_model += 1,
        }
        if row["binary_identical"] == false {
          counts.binary_different += 1;
        }
        row
      }
      Ok(None) => continue,
      Err(error) => {
        counts.errors += 1;
        json!({"status": "error", "error": format!("{error:#}")})
      }
    };
    row["path"] = json!(name.to_string_lossy());
    serde_json::to_writer(&mut *out, &row)?;
    writeln!(out)?;
  }
  out.flush()?;
  eprintln!(
    "{} identical, {} different, {} different number models, {} binary serialization differences, {} errors",
    counts.identical, counts.different, counts.different_number_model, counts.binary_different, counts.errors,
  );
  // Preserve the completed report on verification failures. The optional
  // recompiled tree is kept only when every requested check passed.
  if counts.errors + counts.binary_different != 0 {
    eprintln!("some chunks failed round-trip verification");
    return Ok(ExitCode::FAILURE);
  }
  if args.require_identical && counts.different + counts.different_number_model != 0 {
    eprintln!("some recompiled chunks differ from the original");
    return Ok(ExitCode::FAILURE);
  }
  if let Some(output) = output {
    let _ = output.keep();
  }
  Ok(ExitCode::SUCCESS)
}
