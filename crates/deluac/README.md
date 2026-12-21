# deluac

The Rust SDK for Lua 5.1 through 5.5 bytecode. Add `deluac = "0.6"` to
`[dependencies]` for inspection, lossless encoding and source reconstruction.
The default build is pure Rust and supports `wasm32-unknown-unknown`.

For the **command-line tool**, run `cargo install deluac-cli --locked`.
Add `--force` to replace the executable from `deluac` 0.4.x.

## Recover source

`decompile` returns the Lua source as bytes. It never executes the input.

```rust
# #[cfg(feature = "decompiler")]
fn recover(bytes: &[u8]) -> deluac::decompiler::Result<Vec<u8>> {
    deluac::decompile(bytes)
}
```

For a decoded chunk, use `render_source` to write to an existing buffer.
`source::render_source_with_encoding` lets you choose the Lua string encoding
and output file encoding separately. `source::reconstruct_with_compiler`
accepts a compiler callback for verification.

Use `decompile_with_options` to customize source generation. Pass the same options
with `render_source_with_options` if you have already decoded a chunk.

```rust
# #[cfg(feature = "decompiler")]
fn format_lua(bytes: &[u8]) -> deluac::decompiler::Result<Vec<u8>> {
    use deluac::{GenerateOptions, SourceOptions};
    use deluac::source::{QuoteStyle, TableStyle};

    let options = SourceOptions {
        generate: GenerateOptions {
            indent_width: 4,
            quote_style: QuoteStyle::MinEscape,
            table_style: TableStyle::Expanded,
            ..Default::default()
        },
        ..Default::default()
    };
    deluac::decompile_with_options(bytes, &options)
}
```

Use `chunk.prototypes()` to enumerate the script and nested functions,
then `source::render_prototype` to render one function by ID. For a child,
the result is a function expression with free references to its upvalues.

For stripped code, parse [API declarations](https://github.com/Jx3Cloud/deluac#name-values-with-api-declarations) once and reuse the header across chunks. The header only supplies names in readable mode with heuristic naming.

```rust
# #[cfg(feature = "decompiler")]
fn recover_with_names(bytes: &[u8]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
  use deluac::{decompile_with_header, Header, OptimizationLevel, SourceOptions};

  let header: Header = "---@return string line\nfunction read(path) end".parse()?;
  let options = SourceOptions {
    optimization: OptimizationLevel::Readable,
    ..Default::default()
  };
  Ok(decompile_with_header(bytes, &options, &header)?)
}
```

## Inspect bytecode

```rust
use deluac::{Chunk, LuaVersion};

fn inspect(bytes: &[u8]) -> deluac::core::Result<()> {
    let chunk = Chunk::decode(bytes)?;
    assert_eq!(chunk.version(), LuaVersion::detect(bytes)?);
    for name in chunk.globals()?.writes {
        println!("writes {}", String::from_utf8_lossy(name));
    }
    assert_eq!(chunk.encode(chunk.layout)?, bytes);
    Ok(())
}
```

## Choose features

| Feature | Default | Enables |
| --- | --- | --- |
| `lua51`, `lua52`, `lua53`, `lua54`, `lua55` | All | The corresponding decoder and, when selected, decompiler dialect |
| `decompiler` | Yes | Source reconstruction, verification callbacks and export analysis |
| `wasm-api` | No | Standalone exports on `wasm32-unknown-unknown`. Enables the decompiler |
| `vm` | No | Lua 5.1 support and the bundled Lua 5.1.5 runtime via `mlua`. Requires a C toolchain |

For inspection alone, enable just the dialects you need.

```toml
[dependencies]
deluac = { version = "0.6", default-features = false, features = ["lua54"] }
```

With no features, `LuaVersion::detect` still recognizes all supported dialects.
Cargo can enable more dialects through other dependencies. Check
`LuaVersion::ENABLED` and `decompiler::supports` for the capabilities of a build.

## WebAssembly

Rust code targeting `wasm32-unknown-unknown` can call the default SDK directly.
To build a standalone `deluac.wasm`, run the following commands from the
deluac repository root.

```sh
rustup target add wasm32-unknown-unknown
cargo rustc --locked -p deluac --lib --target wasm32-unknown-unknown \
  --release --features wasm-api --crate-type cdylib
```

The module at `target/wasm32-unknown-unknown/release/deluac.wasm` takes Lua
bytecode and has no host imports. The [TypeScript bindings](https://github.com/Jx3Cloud/deluac/tree/main/bindings/typescript)
load it in JavaScript. In the workspace, `--profile wasm` optimizes for size
and puts the module under `wasm/` in place of `release/`.

## Use the Lua 5.1 VM

Enable `vm` with `cargo add deluac --features vm`. Only load trusted bytecode.

```rust
# #[cfg(feature = "vm")]
# {
use deluac::vm::{load_bytecode, prepare, Lua};

let lua = Lua::new();
let cached = prepare(&lua, "example.lua", b"return 6 * 7")?;
let function = load_bytecode(&lua, "example.lua", &cached)?;
assert_eq!(function.call::<_, i64>(())?, 42);
# }
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Using the individual libraries

`deluac::core`, `deluac::decompiler` and `deluac::vm` re-export
[`deluac-core`](https://docs.rs/deluac-core),
[`deluac-decompiler`](https://docs.rs/deluac-decompiler) and
[`deluac-vm`](https://docs.rs/deluac-vm). Their types and errors are shared
with direct users of the libraries. For example, a decode failure from
`decompile` is a `decompiler::Error::Bytecode` containing a `core::Error`.

The 0.4.x module paths `func`, `listing`, `source`, `exports` and `vm` remain
available with their corresponding features. Enable `vm` explicitly for Lua 5.1
execution. The compiler label is now `vm::BUNDLED_COMPILER`.
