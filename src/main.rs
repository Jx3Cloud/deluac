mod args;
mod compiler;
mod debug;
mod input;
mod output;
mod prototypes;
mod roundtrip;
mod tree;

use anyhow::{ensure, Context, Result};
use args::{Args, Format};
use clap::Parser;
use serde_json::json;
use std::process::ExitCode;

fn main() -> Result<ExitCode> {
  let args = Args::parse();
  let settings = args.settings()?;
  if args.roundtrip {
    return output::write(&args, |out| roundtrip::run(&args, &settings, out));
  }
  if !input::stdin(args.input()) && args.input().is_dir() {
    let dest = args
      .output
      .as_deref()
      .context("directory input requires --output")?;
    ensure!(
      !input::stdin(dest),
      "directory output requires a new directory path"
    );
    let counts = tree::reconstruct_tree(&args, &settings, dest)?;
    match args.format {
      Format::Text => eprintln!(
        "Reconstructed {} chunks and copied {} other files.",
        counts.chunks, counts.copied
      ),
      Format::Json => println!(
        "{}",
        json!({
          "total": counts.chunks + counts.copied,
          "succeeded": counts.chunks,
          "copied": counts.copied,
          "failed": 0,
        })
      ),
    }
    return Ok(ExitCode::SUCCESS);
  }
  let compilers = compiler::Compilers::select(args.luac.as_deref(), args.lua_version)?;
  output::write(&args, |out| {
    output::single(&args, &settings, &compilers, out)
  })
}
