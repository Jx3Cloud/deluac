# deluac-core

Decode, inspect and re-encode Lua 5.1 through 5.5 bytecode in pure Rust.
The `lua51`, `lua52`, `lua53`, `lua54` and `lua55` Cargo features are additive and enabled by default.
Version detection works with any selection of features.

Use `Chunk::decode` for a single file. `Chunk::decode_prefix` validates a
complete chunk and returns it with the untouched remainder of the input.
`chunk.prototypes()` visits functions in preorder with IDs starting at zero.
Each entry includes the parent ID, nesting depth, inherited environment slot
and a borrowed function. `chunk.strip_debug()` removes optional names and
line tables recursively. It preserves definition ranges, executable upvalue
counts and closure bindings, as a stock stripping compiler does.

Build just this library for WebAssembly without a Lua VM, C compiler or CLI dependencies.

```sh
rustup target add wasm32-unknown-unknown
cargo build --locked -p deluac-core --target wasm32-unknown-unknown
```

```rust
use deluac_core::{Chunk, Layout, LuaVersion};

fn inspect(bytes: &[u8], target: Layout) -> deluac_core::Result<Vec<u8>> {
    let version = LuaVersion::detect(bytes)?;
    let chunk = Chunk::decode(bytes)?;
    assert_eq!(chunk.version(), version);
    chunk.walk_instructions(|path, _, instruction| {
        println!("{path:?} {} {}", instruction.pc, instruction.opcode.mnemonic());
    })?;
    let globals = chunk.globals()?;
    for name in globals.writes {
        println!("writes {}", String::from_utf8_lossy(name));
    }
    chunk.encode(target)
}
```

Match `deluac_core::Error` to distinguish an unsupported format from a disabled
dialect or an incompatible number model. `Error::Decode` includes the byte offset
and the underlying error. Normalized graph operations return `bytecode::BlockError`.

`Function::instructions` groups payloads with their opcode. `Chunk::walk_instructions`
also visits nested functions. Program counters refer to the original words.
`Chunk::global_accesses` reports individual sites and `Chunk::globals` summarizes
distinct byte-string names, including non-UTF-8 names. Computed keys are counted separately.
The analysis follows captured environments and straight-line register copies, assumes the
standard meaning of `_G`, and includes unreachable instructions. It never executes Lua.

`Chunk::decode` and `chunk.encode(chunk.layout)` preserve the original bytecode,
including stripped debug tables. Use `Layout::parse` to obtain a target layout
from a reference chunk. `Chunk::convert_layout(bytes, target)` borrows the input
when the header matches. It only decodes the body and allocates a new buffer
when conversion is necessary. Use `Chunk::decode` for a full structural check.

Call `chunk.repair_lua51_upvalue_names()` explicitly to give unnamed upvalue slots
empty Lua strings throughout a Lua 5.1 prototype tree. It returns the number of
slots filled and leaves existing names and later dialects unchanged.
