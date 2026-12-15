# deluac-decompiler

Reconstruct Lua 5.1 through 5.5 source from a `deluac_core::Chunk`. The decompiler
is pure Rust. Use the additive `lua51` through `lua55` features to select dialects.
Use `deluac_decompiler::supports(version)` to check which dialects can be
reconstructed when other dependencies enable more decoders in core.

```rust
use deluac_core::Chunk;
use deluac_decompiler::{render_source, OptimizationLevel};

fn recover(bytes: &[u8]) -> deluac_decompiler::Result<Vec<u8>> {
    let chunk = Chunk::decode(bytes)?;
    let mut output = Vec::new();
    render_source(&chunk, &mut output, OptimizationLevel::Roundtrip)?;
    Ok(output)
}
```

`render_source` emits Lua directly. `source::reconstruct` adds layout information
and marks the output as unverified. Pass a matching compiler callback to
`source::reconstruct_with_compiler` for bytecode and IR verification.
`source::solve_roundtrip` can search for an exact layout using that compiler.

Match `deluac_decompiler::Error` for reconstruction and encoding errors.
`Error::Bytecode` wraps a `deluac_core::Error`, and `Error::Io` retains the
writer's error. The solver returns `SolveError<E>` so `SolveError::Compiler(e)`
keeps your compiler's original error type. A failed initial compilation stops
the solver. A rejected alternative only consumes a search attempt.

`exports::published_names` recognizes module exports copied into the global table.
For direct reads and writes, use `Chunk::globals` in `deluac-core`.
