use crate::args::{Args, Settings};
use crate::compiler::Compilers;
use anyhow::{ensure, Context, Result};
use deluac_core::LUA;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

#[derive(Default)]
pub struct Counts {
  pub chunks: usize,
  pub copied: usize,
}

pub fn reconstruct_tree(args: &Args, settings: &Settings, dest: &Path) -> Result<Counts> {
  let root = args.input();
  let root = root
    .canonicalize()
    .with_context(|| root.display().to_string())?;
  ensure!(
    root.is_dir(),
    "input must be a directory: {}",
    root.display()
  );
  let output = reserve_output(dest, Some(&root))?;
  let mut files = Vec::new();
  let mut directories = vec![(root, output.path().to_owned())];
  while let Some((from, to)) = directories.pop() {
    for entry in fs::read_dir(&from).with_context(|| from.display().to_string())? {
      let entry = entry?;
      let input = entry.path();
      let target = to.join(entry.file_name());
      let kind = entry.file_type()?;
      if kind.is_dir() {
        fs::create_dir(&target).with_context(|| target.display().to_string())?;
        directories.push((input, target));
      } else {
        ensure!(
          kind.is_file(),
          "expected a regular file or directory: {}",
          input.display()
        );
        files.push((input, target));
      }
    }
  }
  // Each worker owns its Lua state, compiler cache and temporary files.
  // Keep the reservation alive until every worker has joined, including on errors.
  let jobs = args
    .jobs
    .or_else(|| thread::available_parallelism().ok())
    .map_or(1, usize::from)
    .min(files.len());
  let next = AtomicUsize::new(0);
  let worker = || -> Result<Counts> {
    let compilers = Compilers::select(args.luac.as_deref(), args.lua_version)?;
    let mut counts = Counts::default();
    while let Some((input, target)) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
      convert(input, target, &mut counts, args, settings, &compilers)
        .with_context(|| input.display().to_string())?;
    }
    Ok(counts)
  };
  let counts = if jobs <= 1 {
    worker()?
  } else {
    thread::scope(|scope| -> Result<Counts> {
      let mut workers = Vec::new();
      for _ in 0..jobs {
        workers.push(
          thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .spawn_scoped(scope, worker)?,
        );
      }
      let mut total = Counts::default();
      for worker in workers {
        let counts = worker
          .join()
          .map_err(|_| anyhow::anyhow!("decompilation worker panicked"))??;
        total.chunks += counts.chunks;
        total.copied += counts.copied;
      }
      Ok(total)
    })?
  };
  let _ = output.keep();
  Ok(counts)
}

/// Reserve a new directory that is removed on failure. The optional source
/// tree has already been canonicalized by the caller.
pub(super) fn reserve_output(dest: &Path, source: Option<&Path>) -> Result<tempfile::TempDir> {
  let name = dest
    .file_name()
    .context("expected a new output directory name")?;
  let parent = output_parent(dest, source)?;
  tempfile::Builder::new()
    .prefix(name)
    .rand_bytes(0)
    .tempdir_in(&parent)
    .with_context(|| format!("create new output directory {}", dest.display()))
}

/// Keep temporary files and final outputs out of trees that are being walked.
pub(super) fn output_parent(dest: &Path, source: Option<&Path>) -> Result<PathBuf> {
  let parent = dest
    .parent()
    .filter(|p| !p.as_os_str().is_empty())
    .unwrap_or(Path::new("."));
  let parent = parent
    .canonicalize()
    .with_context(|| format!("output parent {}", parent.display()))?;
  ensure!(
    !source.is_some_and(|root| parent.starts_with(root)),
    "output must be outside the input tree"
  );
  Ok(parent)
}

fn convert(
  input: &Path,
  target: &Path,
  counts: &mut Counts,
  args: &Args,
  settings: &Settings,
  compilers: &Compilers,
) -> Result<()> {
  let mut file = File::open(input)?;
  let mut bytes = Vec::new();
  (&mut file).take(LUA.len() as u64).read_to_end(&mut bytes)?;
  let mut out = BufWriter::new(File::create_new(target)?);
  if bytes == LUA {
    file.read_to_end(&mut bytes)?;
    let chunk = crate::input::chunk(&bytes, args, settings, compilers)?;
    out.write_all(&crate::output::source(
      args, settings, &chunk, input, compilers,
    )?)?;
    counts.chunks += 1;
  } else {
    out.write_all(&bytes)?;
    io::copy(&mut file, &mut out)?;
    counts.copied += 1;
  }
  Ok(out.flush()?)
}
