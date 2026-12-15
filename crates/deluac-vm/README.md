# deluac-vm

Compile and load Lua 5.1 with the vendored Lua 5.1.5 runtime from `mlua`.
The default `lua51` feature requires a C toolchain. Only load and execute trusted inputs.

```rust
use deluac_vm::{load, Compiler, Lua};

let compiler = Compiler::default();
let chunk = compiler.compile(b"return 6 * 7", "example")?;
let bytes = chunk.encode(chunk.layout)?;
let lua = Lua::new();
let function = load(&lua, "example", &bytes)?;
assert_eq!(function.call::<_, i64>(())?, 42);
# Ok::<(), anyhow::Error>(())
```

`load` accepts text or bytecode. `load_bytecode` adapts a binary chunk to the
VM's layout before loading. Both return a function for the caller to invoke.
Use `adapt_bytecode` to obtain just the converted bytes. The crate re-exports
`mlua` so that callers can use the same runtime types.
