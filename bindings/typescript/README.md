# deluac for TypeScript

Decompile and inspect Lua 5.1 through 5.5 bytecode in Node, Bun or a browser.
The package runs the Rust SDK locally in WebAssembly. It never executes the
input. Source compilation, verification and `--solve` require a Lua compiler
and are available through the native CLI.

## Build from the repository

The bindings are unreleased. From the repository root, use Rust and Bun to
build a local ESM package.

```sh
rustup target add wasm32-unknown-unknown
cd bindings/typescript
bun install --frozen-lockfile
bun run test
bun pm pack
```

`bun run build` builds the JavaScript, type declarations and `dist/deluac.wasm`.
`bun run test` builds first. Install the resulting tarball in your application
with `bun add /path/to/deluac-0.0.0.tgz`. The package has no runtime dependencies.

## Recover source

```ts
import { readFile } from "node:fs/promises";
import { decompile, detectDialect, listProtos } from "deluac";

const bytes = await readFile("script.luac");
console.log(detectDialect(bytes));
console.log(decompile(bytes, { indentWidth: 4, quoteStyle: "prefer-single" }));

const child = listProtos(bytes).find(p => p.parent === 0);
if (child) console.log(decompile(bytes, { proto: child.id }));
```

The browser entry point fetches `deluac.wasm` beside the module at import time.
Serve both files together or use a bundler that handles `new URL(..., import.meta.url)`.
After loading, all calls are synchronous. For large files, use a worker.

```ts
import { decompileWithMeta } from "deluac";

async function inspect(file: File) {
  const bytes = new Uint8Array(await file.arrayBuffer());
  const { source, dialect, protos } = decompileWithMeta(bytes);
  return { source, dialect, protos };
}
```

| Function | Result |
| --- | --- |
| `supportedDialects()` | Dialects enabled in this module |
| `detectDialect(bytes)` | Header dialect such as `"lua5.4"`, including disabled dialects |
| `decompile(bytes, options?)` | Lua source as a JavaScript string |
| `decompileBytes(bytes, options?)` | An independent `Uint8Array` of encoded Lua source |
| `decompileWithMeta(bytes, options?)` | `{ source, dialect, protos }` from one decode |
| `listProtos(bytes)` | Function IDs, parents, depths, line ranges, parameters, varargs, upvalue and instruction counts |
| `disassemble(bytes)` | A listing of the chunk and all nested functions |

Pass a `Uint8Array` or Node `Buffer`. Invalid chunks, unknown options and unsupported
values throw errors. Prototype 0 is the script. Nested functions follow preorder.
Selecting a child returns a function expression whose upvalues are free references.

### Options

The TypeScript declarations in `dist/wasm.d.ts` list the accepted values. The default
matches `deluac::decompile` and omits the CLI verification header.

- Use `proto` to select a function, `ignoreDebug` to discard names and line tables,
  and `optLevel` to favor round trips (`0`) or readability (`3`).
- At `optLevel: 3`, pass [API declarations](https://github.com/Jx3Cloud/deluac#name-values-with-api-declarations)
  as text in `header` to supply heuristic names for stripped chunks. For example,
  `decompile(bytes, { optLevel: 3, header: "function publish(message) end" })`
  can recover the name `message` from a call to `publish`.
- `comment` controls function annotations. Use `namingMode`, `debugLikeIncludeFunction`,
  `indentWidth`, `maxLineLength`, `quoteStyle`, `readableStrings` and `numberFormat`
  to customize the source. Table layout and inlining limits use the same camelCase
  spelling as the other options.
- `stringEncoding` controls interpretation of Lua string bytes. `outputEncoding`
  selects the file codec for `decompileBytes` only. The defaults are `auto` and
  UTF-8, respectively. Unrepresentable literals retain their original bytes
  through Lua escapes.

```ts
import { decompileBytes } from "deluac";

function recoverLegacyFile(bytes: Uint8Array) {
  return decompileBytes(bytes, { stringEncoding: "gb18030", outputEncoding: "gb18030" });
}
```

## Supply your own module

Import `deluac/wasm` for explicit loading. Each instance owns its memory.
You can reuse one compiled module across instances.

```ts
import { createDeluac } from "deluac/wasm";

const response = await fetch("/assets/deluac.wasm");
const module = await WebAssembly.compile(await response.arrayBuffer());
const lua = createDeluac(module);
console.log(lua.supportedDialects());
```

To build a smaller set of dialects directly from the SDK, run this at the
repository root. The output is `target/wasm32-unknown-unknown/wasm/deluac.wasm`.

```sh
cargo rustc --locked -p deluac --lib --target wasm32-unknown-unknown \
  --profile wasm --no-default-features --features wasm-api,lua54 --crate-type cdylib
```

## Wasm interface

The SDK exports memory and synchronous functions with no host imports.
The TypeScript adapter handles this protocol for you. Other hosts can use
the same interface.

1. Call `deluac_input(len)` and write exactly `len` bytes at the returned offset.
   For decompilation, prefix the chunk with UTF-8 JSON options or omit the prefix.
   All other operations take the chunk alone. `deluac_supported_dialects()` needs no input.
2. Call `deluac_decompile(prefix_len)` or `deluac_decompile_with_meta(prefix_len)`
   with the prefix length in bytes. The other exports are `deluac_detect_dialect()`,
   `deluac_list_protos()`, `deluac_disassemble()` and `deluac_supported_dialects()`.
3. The signed return value gives the output length. A negative value indicates
   a UTF-8 error of that absolute length. Read the output at `deluac_output()`
   using the current memory buffer. Copy it before the next call. Either allocation
   can grow memory and invalidate earlier views.

`deluac_decompile` returns encoded source bytes. Dialect detection and disassembly
return UTF-8 text. Prototype lists, supported dialects and source with metadata
use UTF-8 JSON. Use the default output encoding for metadata.
