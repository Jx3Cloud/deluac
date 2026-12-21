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

Choose `OptimizationLevel::Readable` to simplify initializers, table
construction, conditions and returns. For example, equal returns can share
one exit while a call in the condition still runs. Recompiling this output
can produce different instructions. If a function cannot be structured,
the decompiler retries it with layout preservation before using executable
basic blocks. The `readable` pass can still simplify branches in structured
functions that kept their original layout.

Use `source::render_source_with_options` to choose generation settings,
optimization and encodings. `source::solve_roundtrip_with_options` applies
the same formatting and inlining limits to every candidate. For a single
function, `source::render_prototype` accepts an ID from `Chunk::prototypes`.
Function zero produces a script. A child produces an expression whose free
upvalues need bindings in the surrounding Lua scope.

Parse UTF-8 [API declarations](https://github.com/Jx3Cloud/deluac#name-values-with-api-declarations)
into a `source::Header` and pass it to `source::render_prototype_with_header`
to name stripped locals and parameters at readable optimization. Use
`Structured::render_with_header` to try different declarations on the same
lifted tree. Only heuristic naming uses these hints.

## Inspect reconstruction

The `inspection` module separates normalization, analysis, lifting and
rendering. Analysis retains a graph per function for reuse while lifting.
Use `Normalized::lift` to build one graph at a time when you only need
the final statements and rendered source.

```rust
use deluac_core::Chunk;
use deluac_decompiler::{inspection::Normalized, source::SourceOptions, OptimizationLevel};

fn inspect(chunk: &Chunk) -> deluac_decompiler::Result<Vec<u8>> {
  let options = SourceOptions {
    optimization: OptimizationLevel::Readable,
    ..Default::default()
  };
  let normalized = Normalized::new(chunk, 0, &options)?;
  let analysis = normalized.analyze();
  for (id, graph) in analysis.graphs() {
    println!("function {id} has {} instructions", graph.iter().count());
  }
  let structured = analysis.lift(|event| {
    if event.pass == "readable" && !event.before {
      println!("function {} has {} statements", event.id, event.count);
    }
  });
  let stats = structured.statistics();
  println!("{} branches in {} functions", stats.branches, stats.prototypes);
  let mut source = Vec::new();
  structured.render(&mut source)?;
  Ok(source)
}
```

`Structured::statistics` counts the statements before formatting. Its
`layout_required` and `layout_retries` fields distinguish functions that had
to keep their layout for scope from functions that retried after a failed
lift. `block_prototypes` lists the functions that use executable basic
blocks, including failed retries. All three lists use `Chunk::prototypes`
IDs. Use `Structured::visit` to inspect each function's statements. Their
debug representation can change between versions.

## Errors

Match `deluac_decompiler::Error` for reconstruction and encoding errors.
`Error::Bytecode` wraps a `deluac_core::Error`, and `Error::Io` retains the
writer's error. The solver returns `SolveError<E>` so `SolveError::Compiler(e)`
keeps your compiler's original error type. A failed initial compilation stops
the solver. A rejected alternative only consumes a search attempt.

`exports::published_names` recognizes module exports copied into the global table.
For direct reads and writes, use `Chunk::globals` in `deluac-core`.
