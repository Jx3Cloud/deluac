# deluac-vm

Compile and load Lua 5.1 with the vendored Lua 5.1.5 runtime from `mlua`.
The default `lua51` feature requires a C toolchain. Only load and execute trusted inputs.

`load` accepts text or bytecode. `load_bytecode` adapts a binary chunk to the
VM's layout before loading. Both return a function for the caller to invoke.
Use `adapt_bytecode` to obtain just the converted bytes. The crate re-exports
`mlua` so that callers can use the same runtime types.

Match `deluac_vm::Error::UnsupportedVersion` for a different Lua dialect,
`Error::Bytecode` for bytecode adaptation failures and `Error::Lua` for an
`mlua::Error`, including syntax errors in source.

## Prepare once, load repeatedly

`prepare` accepts Lua source with an optional UTF-8 BOM or a Lua 5.1 binary chunk.
It returns an owned `Vec<u8>` in the VM's native layout without executing the code.
You can cache it across Lua states that use the same layout.

```rust
use deluac_vm::{load_bytecode, prepare, Lua};

let cached = prepare(&Lua::new(), "example.lua", b"return 6 * 7")?;
for _ in 0..2 {
    let lua = Lua::new();
    let function = load_bytecode(&lua, "example.lua", &cached)?;
    assert_eq!(function.call::<_, i64>(())?, 42);
}
# Ok::<(), deluac_vm::Error>(())
```

Compatible bytecode keeps its original bytes, including source names and debug
tables. The default path checks only the header before copying bytes into the
cache or passing them directly to Lua. Use `deluac_core::Chunk::decode` for a full
structural check. Layout conversion requires a matching Lua number model.

## Stripped Lua 5.1 upvalues

Lua 5.1's debug API uses the upvalue name table to locate captured values.
If you need access to unnamed slots, request repair when building the cache.
It fills missing entries with empty strings recursively, preserves existing
names, and never guesses the original identifiers.

```rust
use deluac_vm::{prepare_with_options, Lua, PrepareOptions};

fn prepare_for_debug(lua: &Lua, bytes: &[u8]) -> deluac_vm::Result<Vec<u8>> {
    let options = PrepareOptions { repair_upvalue_names: true };
    prepare_with_options(lua, "module.lua", bytes, options)
}
```
