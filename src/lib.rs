//! Decode Lua 5.1 through 5.5 chunks according to their producer's serialized layout.
//! Each dialect has an additive Cargo feature (`lua51` through `lua55`).
//! All are enabled by default. See [func::LuaVersion::ENABLED] for this build.
mod bytecode;
mod dialect;
pub mod exports;
pub mod func;
mod ir;
pub mod listing;
mod pass;
mod registers;
mod render;
mod simplify;
pub mod source;
mod structure;
#[cfg(feature = "lua51")]
pub mod vm;
