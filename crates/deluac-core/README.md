# deluac-core

Decode, inspect and re-encode Lua 5.1 through 5.5 bytecode in pure Rust.
The `lua51`, `lua52`, `lua53`, `lua54` and `lua55` Cargo features are additive and enabled by default.
Version detection works with any selection of features.

```rust
use deluac_core::{Chunk, Layout, LuaVersion};

fn inspect(bytes: &[u8], target: Layout) -> anyhow::Result<Vec<u8>> {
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

`Function::instructions` groups payloads with their opcode. `Chunk::walk_instructions`
also visits nested functions. Program counters refer to the original words.
`Chunk::global_accesses` reports individual sites and `Chunk::globals` summarizes
distinct byte-string names, including non-UTF-8 names. Computed keys are counted separately.
The analysis follows captured environments and straight-line register copies, assumes the
standard meaning of `_G`, and includes unreachable instructions. It never executes Lua.

`Chunk::encode` changes the serialized layout within the original bytecode version.
Use `Layout::parse` to obtain the target layout from a reference chunk.
