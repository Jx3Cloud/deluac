#![doc = include_str!("../README.md")]
use deluac_core::{func, listing, registers, LuaVersion};

mod bytecode;
mod dialect;
pub mod exports;
mod ir;
mod pass;
mod render;
mod simplify;
pub mod source;
mod structure;

pub use source::{reconstruct, render_source, OptimizationLevel};

/// Whether this build can reconstruct the given dialect. Other dependencies
/// can enable additional decoders in `deluac-core` through Cargo feature unification.
pub const fn supports(version: LuaVersion) -> bool {
  match version {
    LuaVersion::Lua51 => cfg!(feature = "lua51"),
    LuaVersion::Lua52 => cfg!(feature = "lua52"),
    LuaVersion::Lua53 => cfg!(feature = "lua53"),
    LuaVersion::Lua54 => cfg!(feature = "lua54"),
    LuaVersion::Lua55 => cfg!(feature = "lua55"),
  }
}

fn require_enabled(version: LuaVersion) -> std::io::Result<()> {
  if supports(version) {
    return Ok(());
  }
  Err(std::io::Error::new(
    std::io::ErrorKind::Unsupported,
    format!(
      "Lua {version} decompilation is disabled. Rebuild deluac-decompiler with --features lua{:x}",
      version as u8
    ),
  ))
}
