#![doc = include_str!("../README.md")]
use deluac_core::{func, listing, registers, LuaVersion};

mod bytecode;
mod dialect;
mod error;
pub mod exports;
pub mod inspection;
mod ir;
mod pass;
mod render;
mod simplify;
pub mod source;
mod structure;

pub use error::{Error, Result, SolveError};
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

fn require_enabled(version: LuaVersion) -> Result<()> {
  if supports(version) {
    return Ok(());
  }
  Err(Error::VersionDisabled(version))
}

#[cfg(all(test, feature = "lua51"))]
type TestResult<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
