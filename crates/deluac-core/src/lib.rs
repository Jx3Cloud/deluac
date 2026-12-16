#![doc = include_str!("../README.md")]
pub mod bytecode;
mod error;
pub mod func;
pub mod globals;
pub mod instruction;
pub mod listing;
pub mod registers;

pub use error::{Error, Result};
pub use func::{Chunk, Constant, Function, Layout, LuaVersion, Prototype, UpvalueBinding, LUA};
pub use globals::{GlobalAccess, GlobalAccessKind, Globals};
pub use instruction::{Argument, Instruction, Opcode};
