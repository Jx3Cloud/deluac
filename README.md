# deluac

`deluac` recovers Lua source from Lua 5.1 through 5.5 bytecode. Use the [Rust SDK](#rust-sdk), the [TypeScript bindings](#typescript-and-webassembly) or the [CLI](https://crates.io/crates/deluac-cli). The bundled Lua 5.1.5 compiler requires a C toolchain.

The [browser playground](site/README.md) lets you edit examples, inspect their bytecode and compare Readable and Roundtrip output. All compilation and decompilation happen locally in the browser.

## Command line

Install the CLI from crates.io. Add `--force` to replace an executable installed by the old `deluac` package.

```sh
cargo install deluac-cli --locked
deluac script.luac
deluac script.luac -o recovered.lua
deluac --disassemble script.luac
deluac -D lua51 --source script.lua
```

### Migrating from the 0.5.0 CLI

Version 0.6 decompiles bytecode by default. Update scripts that used `--source` for bytecode or relied on the default instruction listing.

| Task | 0.5.0 | 0.6.0 |
| --- | --- | --- |
| Recover Lua source | `deluac --source file.luac` | `deluac file.luac` |
| List instructions | `deluac file.luac` | `deluac --disassemble file.luac` |
| Recover a directory | `deluac --source scripts --output-dir out` | `deluac scripts -o out` |
| Compile source and decompile the result | Compile separately | `deluac -D lua54 -s file.lua` |

Use one input per invocation. A positional path and `-i/--input` both read bytecode. `-s/--source` takes **Lua text** and compiles it without executing it. Select a source dialect with `-D/--dialect` (`lua5.1`, `lua51` or `5.1` through 5.5) or select an exact [compiler release](#selecting-the-verification-compiler) with `--lua-version`. A dialect given with bytecode must match its header. Source compilation strips optional debug tables by default. Add `--strip false` to keep names and line tables. `--ignore-debug` ignores debug names and source locations after decoding.

Use `-` for stdin or stdout. For a single input, `-o/--output` writes to a temporary file beside the destination and replaces the destination on success. A diagnostic listing can be written to a new file but never replaces an existing file. The output path must differ from the input and every [`--header` file](#name-values-with-api-declarations).

```sh
deluac -i - --comment none < script.luac > recovered.lua
deluac -s - -D lua5.2 --strip false < script.lua
deluac -i script.luac --format json -o recovered.json
```

The default `-p/--parse-mode strict` requires one complete chunk. `permissive` allows trailing bytes after that chunk. It still validates the header, prototypes and debug tables. For single-file generation, `-g/--generate-mode permissive` can emit a marked diagnostic listing and exit with status 2 if source reconstruction fails. `strict` reports the error without a listing. The renderer can recover some unstructured control flow as executable Lua using explicit basic blocks in either mode.

`--format json` wraps a single result in an object with `dialect`, `kind`, `protoId`, `protoCount`, `failedProtos` and `source`. The kind is `source`, `disassembly` or `diagnostic-pseudocode`. JSON source requires UTF-8 output. Directory runs produce a summary and `--roundtrip` always emits JSON Lines.

### Inspect functions and passes

```sh
deluac --list-protos --format json script.luac
deluac --proto 1 --comment none script.luac
deluac --disassemble --proto 1 script.luac
deluac --line 42 script.luac
deluac --dump parser,transformer,analysis,ast --stop-after ast -t script.luac
deluac --proto 1 --proto-depth all --dump-pass simplify --dump ast script.luac
```

`--list-protos` numbers functions in preorder, starting with the script at ID 0. Its JSON form includes each function's children, source range and string constants. `--proto N` selects a subtree for source generation. A child renders as an anonymous function expression with free upvalues. With `--disassemble` it selects just that function's instructions. `--line N` lists functions whose definitions start on that line.

| Stage | What the dump contains |
| --- | --- |
| `parser` or `parse` | Chunk layout, constants and original instructions |
| `transformer` or `transform` | Normalized register instructions |
| `analysis` | Basic blocks, successors and register effects |
| `ast` | Structured statements or an indication that the function uses basic blocks |
| `generate` | Recovered Lua |

Use `-d/--debug` to dump the final requested stage. `--stop-after` stops at a stage even without a dump. `--dump-pass` accepts `normalize`, `simplify`, `expose-labels`, `readable` and `trim-return`, separated by commas. It records the input and output of passes that actually run. `-t/--timing` reports elapsed time for each completed stage. `--detail summary|normal|verbose`, `-c/--color auto|always|never` and `--proto-depth N|all` control the display. Depth defaults to zero, with one-line summaries of direct children. Generated Lua always includes the selected function's nested definitions. Treat the statement dumps as diagnostics whose representation can change.

### Customize recovered Lua

```sh
deluac --preset readable --indent-width 4 --quote-style min-escape script.luac
deluac --preset exact --comment none --number-format hex script.luac
deluac --table-style aligned --table-align-width 80 --table-align-cells auto script.luac
```

Explicit options override preset defaults regardless of their order.

| Preset | Settings |
| --- | --- |
| `readable` | Heuristic names, minimal comments and aligned tables with eligible integer keys omitted |
| `exact` | Strict parsing and generation, numbered fallback names, full comments, escaped string bytes and balanced tables with explicit keys |
| `ai` | Heuristic names, minimal comments and compact tables with eligible integer keys omitted |

`--preset exact` chooses a style. Use `--roundtrip --require-identical` to enforce executable equality.

- `-n/--naming-mode heuristic|simple|debug-like` controls fallback names. Usable debug names take precedence. `--debug-like-include-function false` omits the function ID from numbered parameters and registers.
- `--comment minimal` includes the verification header and function line ranges. `full` adds per-function statistics. `none` omits these annotations and skips automatic verification unless `--solve` is requested. `true` and `false` alias `full` and `none`.
- `--indent-width` sets spaces per level, from 0 to 64. `--max-line-length` sets a preferred width for expressions and tables. At `-O3`, calls, function headers, loop headers, assignments and returns wrap at syntax boundaries with a default width of 100 characters. A function kept on its original single line can exceed the default. Long names and string literals stay intact at any width. `--quote-style` accepts `prefer-double`, `prefer-single` and `min-escape`. `--number-format decimal|hex` formats integer literals and preserves the float subtype on Lua 5.3 and later. `--readable-strings false` uses escapes for non-ASCII bytes.
- `--table-style compact|balanced|aligned|expanded` controls constructor layout. In aligned tables, `--table-align-eq` and `--table-align-eq-max-spaces` control key padding. `--table-align-width`, `--table-align-string-width` and `--table-align-cells auto|left|right` control grids. `--table-drop-index-keys` can replace a complete sequence of explicit `[1]` through `[n]` fields with list entries when every value is a non-nil scalar literal. This can change allocation instructions.
- `--return-inline-max-complexity`, `--index-inline-max-complexity`, `--args-inline-max-complexity` and `--access-base-inline-max-complexity` can keep a temporary in its original position when combining expressions would exceed a limit. Operators, lookups, calls and constructed fields each cost one. A limit of zero keeps even a single operation separate when a temporary is available.

Boolean options with optional values accept `true` or `false`. A bare option means `true`. Place it after the positional input or before another option.

### Optimization and verification

The [analysis and transform inventory](PASSES.md) describes the rules used during lifting, simplification and source layout, with their code entry points. The decompiler code uses the [MIT license](LICENSE). The third-party corpus sources have their own [licenses and attributions](tests/corpus/samples/README.md).

Both levels use the same naming and formatting options. The default, `-O0`, favors bytecode roundtrips. It preserves explicit return branches, recoverable unreachable regions after an early return, and some unused initial values whose declarations affect Lua register allocation.

Use `-O3` for simpler Lua when equivalent behavior matters more than reproducing the compiler's instructions. The `--preset readable` style is independent of this choice. You can combine them with `deluac -O3 --preset readable script.luac`.

- With heuristic naming and stripped debug information, `local value1 = require("net.client")` can become `local client = require("net.client")`. Imports with the same leaf name can use `net_client` and `db_client`. Other clues include a returned module table with named functions, the results of `pcall` and the iterator in a `for` loop. Two scopes can give the same register different names. A local helper stored as `m.parse` can take the name `parse`. A direct call to `string.find` can suggest `text` and `pattern` for its inputs. A local table filled by appending entries and passed to `table.concat` can become `parts`. For `string.gsub`, the two results can be `result, replacements`. These hints describe usage and can differ from the original names. When debug information is available, the last store into a new table can identify its original name, including in a declaration such as `local count, rows = 0, {first}`.
- A fresh `local a = nil` followed by `a = 1` can become `local a = 1`. For `local a, b`, deluac checks each binding separately. A closure created after the assignment sees the new value, including when each iteration has its own local. A recursive local function can introduce its own name with `local function`. A read on another path or a callback created inside the initializer can still observe the initial `nil`. Clearing an existing binding can also release the last strong reference to an object in a weak table. A captured binding can also use a lazy update such as `cache = cache or create()`. A store through a table can invoke a setter on the skipped path, so it keeps its guard. When a fresh local is updated immediately, a single use can become part of its initializer, as in `local name = opts.name or init()`.
- If both arms return the same values, deluac can emit one return. For example, `if probe() then return 1 else return 1 end` becomes a call to `probe()` followed by `return 1`. A field lookup that could raise an error or invoke a metamethod can stay in a short scope such as `do local _ = t.key end`. Before another lookup, the same short scope can keep a call’s result in its original slot. A conditional call can use the scope of its own branch.
- Opposite boolean returns can become `return a < b` for a comparison or `return x and true or false` for a value of unknown type. Lua 5.1.2 can skip the `true` in `(x or y) and true or false` and return `x` itself. For Lua 5.1 bytecode, deluac can use `if x or y then return true end` followed by `return false`. A conversion inside another expression or a list of results can still need `not not`.
- Conditions that lead to the same action in an `if`/`elseif` chain can share it. Two independent `if` statements can both run, so their actions stay separate. At the end of a function, `if ok then log() return end` needs just `if ok then log() end`. When the guarded work contains another decision or loop, `if not ok then return end` can move that work out one indentation level. A bare return inside a loop still exits the function.
- A boolean can supply the short-circuit result of a scalar return. For example, `if x == nil then return false else return y end` becomes `return x ~= nil and y`. Returning `true` on any truthy input still requires a boolean result, even when the input is `0` or an empty string.
- Repeated tests can use what earlier operands established. For example, `a and b and (a or check())` becomes `a and b`. In `a and update() and (a or check())` the last read stays because `update()` could reassign `a`. A returned `x ~= nil and x` keeps the comparison because it yields `false` for `nil`. When followed by `or other`, both values take the fallback, so `x or other` suffices.
- A conditional `goto` to the end of a `for` loop can become an `if` around the remaining work. A closure created there still captures a separate local for each iteration. The test `if check(v) then` and the following `local n = v + 1` can use the same VM register without giving the test result the name `n`.
- Repeated negations such as `not a or not b or not check(c)` can become `not (a and b and check(c))`. Both versions call `check` only when `a` and `b` are truthy.
- A call can move out of a condition when its result cannot change the branch. For `if active or check(item) and false then return active end`, the output can test `active` alone and call `check(item)` after the early return.
- If two branches both finish with `send(item)`, deluac can move that call after the `if`. A difference in just one argument can become `send(flag and "yes" or "no")`. Separate branches keep a possible `nil` or `false` result, the order of method lookups and the lifetimes of captured locals.
- A simple selection between literals can become `local n = ready and 1 or 0`. In Lua, zero and the empty string are truthy. A variable or a call in place of `1` might yield `false` or `nil`, so the same rewrite would incorrectly select `0`.
- An assignment can disappear when every path replaces its value or returns before a read or callback. For example, if `if ready() then x = 42 end` immediately precedes `x = 3`, only `ready()` needs to run before the update to an uncaptured local. If both branches replace the initial literal in `local x = 42`, the declaration can become `local x` and keep its stack slot.
- Returning two copies of a call result still requires just one call. After `local x = fetch()`, a final `local y = x` followed by `return y, y` can become `return x, x`. A swap of private locals immediately before `return a, b` can become `return b, a`.
- A private local used only to return a result can disappear. For example, `local x = f()` followed by `return x` becomes `return (f())`. The parentheses keep exactly one result even if `f` returns no values or several. A branch can return its value directly when all paths supply the result. The same rule can give `return read() or fallback`, `return load(id).name` or, for a tail call, `return use((read()))`. In `return (use(x))` the caller stays active. Keeping its local can matter if `use` drops the argument and inspects a weak table. A call to `data:use` would look up the method before evaluating its arguments, so an earlier `read()` keeps its own statement. A second use such as `return x, x.key` keeps the stored value.
- A loop that starts with `if not ready() then break end` can put `ready()` in its `while` condition. A call that computes a local used later in the loop stays in the body. When the only exit test comes last, `repeat … until done(item)` lets the test see the current iteration’s `item`.
- When a loop saves the first match just to return it after a `break`, the matching branch can return it directly. The final return still supplies the default. A search can find `false` and return `nil` on a miss. If the match comes from a call, `return (fetch(i))` keeps exactly one value. On Lua 5.4 and 5.5, a generic iterator can supply a closing value. The `break` stays when cleanup could observe the loop variables.
- Lua fills missing assignment and iterator values with `nil`. A loop can simply use `for key, value in next, t do`. In `for key in next, (get_table()) do` the parentheses keep extra results from changing the initial key or supplying a value to close. A final `nil` can stay explicit in `t[i], i = value, nil` because the order of writes matters when a store calls user code. Explicit `nil` arguments and return values still count.
- Short local declarations such as `local x, y = point.x, point.y` can stay together when the debug lifetimes start together. With stripped input, deluac looks for distinct fields of one binding. It keeps the declarations separate if one initializer uses the other local or the line would exceed the preferred width. Locals used only inside one branch or iteration can be declared there, even when a single nil write also clears an earlier binding. A `do` block can keep a closure’s private locals together and let other values become collectible at the original scope boundary.
- A dotted function declaration whose first parameter is named `self` can use method syntax, such as `function t:send(message)`. With stripped input and heuristic naming, calls between methods on the same table can identify the receiver. For instance, `function t.send(arg1) return arg1:flush() end` can become `function t:send() return self:flush() end` when `t.flush` is defined on that table. Reading a field from an argument alone leaves the receiver explicit. A call such as `t.send(t, message)` can become `t:send(message)` when looking up the method cannot reassign the local `t`.
- Parallel assignments keep the order of calls and stores, including keys or receivers saved before a call. A new private table can collect consecutive writes to distinct keys, as in `{ name = name, tags = { 1, 2 }, ready = false }`. A self-reference such as `t.inner = { parent = t }` still needs a separate statement. On Lua 5.4 and 5.5, `t[k] = value` can use plain brackets when `k` is a local. A key or value that might replace `t` can still require parentheses, as in `(t)[next_key()] = value`.
- Short literal strings can join, including in keys such as `t["r" .. "ow"]`, which can become `t.row`. Lua groups concatenation from the right. This lets `x .. "a" .. "b"` become `x .. "ab"`. The expression `"a" .. "b" .. x` keeps both literals because `__concat` can see `"b"`. The renderer joins bytes before escaping them and leaves numbers alone.

Some functions need their original register layout to preserve captures, to-be-closed locals, global bindings or the lifetime of an object. A `do … end` block can end a local before the first call in an `if` arm reuses its slot. When an initial pass uses tables to hold captured locals, deluac retries the function with the original layout. It uses that result if it can keep the locals in ordinary Lua scopes. It also retries a function that could not be structured before falling back to executable basic blocks. These functions can still group short declarations, simplify conditions and return a fresh initializer in its original slot. For example, `local t = { read() }` followed by `return t` can become `return { read() }`, keeping every result from `read()` in the table. Use `-O3 --dump-pass readable` to inspect this step. Both optimization levels apply to single files, directory reconstruction and `--roundtrip`.

At `-O3`, a final `local ignored = send(item)` can become `send(item)`. The call still runs once and the function still returns no values. A conditional call such as `local ignored = ready and send(item)` can become `if ready then send(item) end`. If even one result is needed, deluac keeps the result positions. It can also drop an unread copy of an unchanged argument at function entry.

An apparently unused assignment can release an earlier object before the next call or lookup. A callback can force collection and inspect a weak table, including one that held a temporary from an earlier call. In `local key = row.x` followed by `return report(1, key)`, moving `row.x` inside the call can overwrite an earlier reference before the lookup. In that case `-O3` keeps the local. A later unused update can disappear if the local already holds a scalar and nothing reused its slot. A comparison can stay in the form `if a < b then end` when saving its result in a temporary would release a reference before another callback. When a call, a table constructor or a concatenation reuses those slots, the previous local scope can end there. If simplification loses a write that a callback could observe, deluac recovers the original layout. Collection timing can still vary when an object is already dead and only unused VM stack slots retain it.

With debug information, `-O3` can give separate names to locals that share a register. For example, one loop can use `i, item` and the next can use `key, value`. The renderer checks when each binding begins and avoids hiding a global, upvalue or enclosing local. When a closure captures a local before another binding takes over its register, a `do … end` block can keep the two lifetimes separate.

At `-O3`, generated names for unread parameters and locals can get an underscore prefix. For example, `function selectSecond(_arg1, arg2) return arg2 end` keeps both argument positions. Reads through closures count as uses. Debug names and the explicit `debug-like` naming mode take precedence.

With stripped input and heuristic naming, `-O3` uses numbers for result positions and letters to distinguish calls whose local names would overlap. Only the final expression in a list can supply extra results, and parentheses can limit it to one.

| Calls in the same scope | Inferred local names |
| --- | --- |
| One `reader:GetEntry()` with two results | `entry_1, entry_2` |
| Two `reader:GetEntry()` calls with one result each | `entry_a` and `entry_b` |
| Two `reader:GetEntry()` calls with two results each | `entry_a1, entry_a2` and `entry_b1, entry_b2` |
| The same two calls with declared results `line, offset` | `line_a, offset_a` and `line_b, offset_b` |

A later field store or an [API declaration](#name-values-with-api-declarations) can supply more specific names. A single call with distinct roles keeps `line, offset`. In the last example, if `offset_a` already names a global or upvalue, the first pair becomes `line_b, offset_b`. Letters continue with `aa` and `ab` after `z`. Locals in disjoint scopes can reuse a name.

By default, each reconstructed chunk starts with a Lua comment that records the original binary layout and the optimization level. When a compiler is available, the comment names it and reports executable bytecode equality and both indexed and resolved IR equality. Differences name the first affected prototype. Add `--solve` to try alternate layouts before reporting the emitted result.

### Name values with API declarations

For stripped chunks, pass a UTF-8 declaration file to `-O3` with heuristic naming. The renderer reads the declarations once per command and never executes them.

```sh
deluac -O3 --header streams.d.lua script.luac
deluac -O3 --header streams.d.lua --header app.d.lua input/ -o recovered/
```

For example, save these declarations as `streams.d.lua`.

```lua
---@class Reader
Reader = {}

---@return string line
---@return integer offset
function Reader:GetEntry() end

function Reader:seek(start, count) end

---@return Reader reader
function files.open(path) end

---@type Reader
primary = nil
```

The result type of `files.open` identifies the receiver of `GetEntry`. The parameter names of `seek` can travel back through a wrapper to its caller. For example, recovered Lua can look like this.

```lua
local function seek(start, count)
  primary:seek(start, count)
end

function loadFrom(path)
  local reader = files.open(path)
  local line, offset = reader:GetEntry()
  local start, count = bounds()
  seek(start, count)
  return line, offset
end
```

Headers support a small LuaLS-style subset.

- Use empty `function` declarations for globals, dotted functions and colon methods. Write the signature on one line. The closing `end` can follow on its own line.
- On a value typed as `Reader`, `reader.scan(prefix)` uses `function Reader.scan(prefix) end`. A dot call passes no implicit receiver. A more specific declaration such as `function primary.scan(index) end` takes precedence on that global.
- Use `---@class Reader` with `Reader = {}` and `---@type Reader` with `primary = nil`. Use `---@param input Reader` to give an argument a type. Types can be simple or dotted names with an optional `?`.
- Repeat `---@return` in order or use `---@return string line, integer offset`. Omit the name or write `_` to leave a position unnamed. A final `...` leaves additional arguments unspecified.
- A method name by itself doesn't identify its receiver. For unknown receivers, opt in to a shared signature with `function _:seek(start, count) end`. A known type uses its own declarations.
- Repeated headers can share identical declarations. Conflicting definitions, unsupported annotations and executable statements produce a file and line error.

Usable debug names take precedence. `--ignore-debug` discards them. The renderer follows stable copies, read-only captures and calls between functions in the chunk. An argument with a field or import name keeps it when passed to a function with a different parameter name. The renderer drops conflicting hints and avoids hiding globals and upvalues. Headers have no effect on `-O0`, `--solve`, `simple` or `debug-like` naming.

## Rust SDK

Add the [`deluac` crate](https://crates.io/crates/deluac) for a single entry point to the libraries.

```sh
cargo add deluac
```

```rust
fn recover(bytes: &[u8]) -> deluac::decompiler::Result<Vec<u8>> {
    deluac::decompile(bytes)
}
```

`decompile` returns source bytes without a verification header. `deluac::decompile_with_options` accepts `SourceOptions` for formatting, optimization and encoding. To inspect a chunk or choose output settings, decode it once with `deluac::Chunk::decode` and use `deluac::source` on that chunk. The default SDK supports all five dialects in pure Rust, including WebAssembly. Enable `vm` for the bundled Lua 5.1 runtime. See the [SDK feature guide](crates/deluac/README.md#choose-features) for smaller builds.

## TypeScript and WebAssembly

The [TypeScript bindings](bindings/typescript) load the Rust SDK directly in browsers, Node and Bun. Build the local package from the repository with Bun after installing the Rust target.

```sh
rustup target add wasm32-unknown-unknown
cd bindings/typescript
bun install --frozen-lockfile
bun run build
```

```ts
import { decompile, detectDialect } from "deluac";

function recover(bytes: Uint8Array) {
  const dialect = detectDialect(bytes);
  const source = decompile(bytes, { indentWidth: 4, quoteStyle: "prefer-single" });
  return { dialect, source };
}
```

For a standalone module, run the following command at the repository root. Cargo writes `target/wasm32-unknown-unknown/wasm/deluac.wasm`. The module needs no host imports, JavaScript tooling or Lua VM.

```sh
cargo rustc --locked -p deluac --lib --target wasm32-unknown-unknown \
  --profile wasm --features wasm-api --crate-type cdylib
```

Rust applications targeting WebAssembly can depend on `deluac` with its default features. The optional `wasm-api` feature adds the [exports for foreign callers](bindings/typescript#wasm-interface).

## Workspace

| Package | Responsibility | Runtime dependencies within the workspace |
| --- | --- | --- |
| [deluac](crates/deluac) | Rust SDK with shared library types and one-call decompilation | Core, optionally decompiler and VM |
| [deluac-core](crates/deluac-core) | Binary formats, layout conversion, instruction traversal, disassembly and global accesses | None |
| [deluac-decompiler](crates/deluac-decompiler) | Instruction normalization, IR, source reconstruction, export discovery and verification callbacks | Core |
| [deluac-vm](crates/deluac-vm) | Bundled Lua 5.1 compilation, layout adaptation and loading with `mlua` | Core |
| [deluac-cli](src/main.rs) | The `deluac` command, compiler selection, directory handling and JSON reports | Core, decompiler and optionally VM |

Core and the decompiler build in pure Rust for every dialect. The decompiler's Lua 5.1 execution tests use the VM as a development dependency. Run `cargo test --workspace --locked` for all five packages or `cargo test -p deluac --all-features --locked` for the SDK with VM support.

For WebAssembly, run `cargo build --locked -p deluac-core --target wasm32-unknown-unknown` after installing the target with rustup. [Core](crates/deluac-core) can inspect and convert bytecode without a VM. A matching layout lets `Chunk::convert_layout` borrow the input directly.

For repeated Lua 5.1 loads, [`deluac_vm::prepare`](crates/deluac-vm/README.md#prepare-once-load-repeatedly) compiles source or adapts bytecode into an owned buffer for `load_bytecode`. Stripped chunks retain their original debug data by default. Use `prepare_with_options` to [repair missing upvalue names](crates/deluac-vm/README.md#stripped-lua-51-upvalues).

### Migrating Rust code

- With `deluac = "0.6"`, you can keep the 0.4.x imports `deluac::func`, `deluac::listing`, `deluac::source` and `deluac::exports`. If you disable default features, enable `decompiler` alongside the desired dialects for source reconstruction and exports.
- Enable `vm` explicitly to use `deluac::vm`. The compiler label moved to `deluac::vm::BUNDLED_COMPILER`. Only load bytecode you trust.
- `deluac::core`, `deluac::decompiler` and `deluac::vm` re-export `deluac_core`, `deluac_decompiler` and `deluac_vm` respectively. The SDK and direct dependencies share the same types. Use `chunk.globals()?` for static reads and writes and `exports::published_names` for records copied into the global table.
- Core, the decompiler and the VM each export their own `Error` and `Result<T>`. Match the variants to handle specific failures. The decompiler and VM convert core errors to `Error::Bytecode` through `?`. Only the CLI depends on `anyhow`.
- `source::solve_roundtrip` returns `Result<SolvedSource, SolveError<E>>`. Match `SolveError::Compiler(e)` to handle an initial compiler failure or `SolveError::Decompile(e)` to inspect a reconstruction failure.
- `source::reconstruct` and `source::reconstruct_with_optimization` now emit unverified source for every dialect. To retain Lua 5.1 verification, pass a compiler to `source::reconstruct_with_compiler`. The CLI still selects the bundled verifier automatically.

```rust
use deluac::Chunk;
use deluac::source::{reconstruct_with_compiler, OptimizationLevel};
use deluac::vm::{Compiler, BUNDLED_COMPILER};

fn recover_lua51(input: &[u8]) -> deluac::decompiler::Result<Vec<u8>> {
    let original = Chunk::decode(input)?;
    let compiler = Compiler::default();
    let mut output = Vec::new();
    reconstruct_with_compiler(
        &original, &mut output, OptimizationLevel::Roundtrip, BUNDLED_COMPILER,
        |source| compiler.compile(source, "recovered"),
    )?;
    Ok(output)
}
```

### Choosing Lua versions at build time

Cargo enables `lua51`, `lua52`, `lua53`, `lua54` and `lua55` by default. Features are additive. To build for a subset, disable the defaults and select one or more versions.

```sh
cargo build --release --no-default-features --features lua54
cargo install deluac-cli --locked --no-default-features --features lua52,lua54,lua55
```

For the CLI, `lua51` pulls in `deluac-vm`, the bundled Lua 5.1.5 compiler and the C toolchain requirement. It also enables verification with an external Lua 5.1.2 compiler. Both releases share the same chunk format. For the SDK, `lua51` stays pure Rust unless you also enable `vm`.

`deluac --help` lists the enabled versions and verification releases. A disabled chunk reports the feature needed to read it. With no features enabled the crate builds and accepts no Lua chunks.

Library users can set `default-features = false` and `features = ["lua54"]` on both `deluac-core` and `deluac-decompiler`. All `LuaVersion` variants remain available, and `LuaVersion::detect` can identify a disabled dialect. Use `LuaVersion::ENABLED` to list the decoders or `version.is_enabled()` to check one. Cargo can enable extra decoders through other dependencies. Use `deluac_decompiler::supports(version)` to check whether you can also reconstruct source.

### Selecting the verification compiler

The CLI detects the Lua version from each chunk, including in mixed directories. The header omits the patch release. For exact comparisons, select the release that produced the input.

| Cargo feature | CLI option | Compiler used without `--luac` |
| --- | --- | --- |
| `lua51` | `--lua-version 5.1.2` | `luac5.1.2` on `PATH` |
| `lua51` | `--lua-version 5.1.5` | Bundled compiler, the default for Lua 5.1 |
| `lua52` | `--lua-version 5.2.4` | `luac5.2` on `PATH`, also the default program for Lua 5.2 |
| `lua53` | `--lua-version 5.3.6` | `luac5.3` on `PATH`, also the default program for Lua 5.3 |
| `lua54` | `--lua-version 5.4.9` | `luac5.4` on `PATH`, also the default program for Lua 5.4 |
| `lua55` | `--lua-version 5.5.1` | `luac5.5` on `PATH`, also the default program for Lua 5.5 |

Use `--luac PROGRAM` to supply a compiler path. The CLI checks its output against the input dialect and checks its reported release when you specify `--lua-version`. If automatic selection cannot find the external compiler, bytecode input still produces reconstructed Lua with a verification warning. Source input, `--solve` and `--roundtrip` require a matching compiler.

For other patch releases of a supported dialect, pass the matching compiler directly. For example, use `deluac --roundtrip --luac /opt/lua-5.4.4/bin/luac input.luac`. Omit `--lua-version` in that case. Patch releases can encode unused varargs and constants differently.

Lua 5.3 and later distinguish integers and floats. The renderer preserves that distinction in literals such as `2` and `2.0`, keeps integer division (`//`) separate from division (`/`), and preserves the grouping of bitwise operations. Verification checks the widths of both `lua_Integer` and `lua_Number`. For a custom build, supply a compiler with the same numeric configuration.

For Lua 5.4 and later, the renderer uses `<close>` to preserve cleanup on normal exits and errors. Capture descriptors can also identify `<const>` locals. For Lua 5.5 it can recover checked `global` declarations and named varargs such as `function(...args)`. The compiler can discard a source annotation or fold a constant away. Some jumps and overlapping scopes require a block-based fallback, which can preserve execution while producing different bytecode.

### String and output encodings

Use `--string-encoding ENCODING` to choose how to interpret the string bytes stored in the chunk. The default, `auto`, uses unambiguous strings in the chunk to decide how to display strings that are valid in both UTF-8 and GB18030. Explicit names and aliases come from `encoding_rs`, including `big5`, `shift_jis`, and `windows-1252`. The alias `iso-8859-1` selects Windows-1252. [Encoding names and aliases](https://encoding.spec.whatwg.org/#names-and-labels)

Use `--output-encoding ENCODING` to choose the reconstructed file's encoding. It accepts ASCII-compatible `encoding_rs` codecs and defaults to UTF-8. UTF-16 and ISO-2022-JP are available for interpreting strings. The renderer writes readable text directly in a literal when Lua reads it back as the original bytes. Otherwise it uses byte escapes and includes a readable comment when possible. Both options work for bytecode and source input, including `--roundtrip` and `--solve`. Source input is passed to the selected compiler as bytes.

```sh
cargo run -- --string-encoding shift_jis --output-encoding shift_jis script.luac -o recovered.lua
```

### Reconstruct a directory

Use `-j/--jobs` to select a worker count. The default follows the available CPU count.

```sh
cargo run --release -- scripts --output recovered --jobs 4 --format json
```

The command identifies compiled chunks by their Lua signature, including chunks with unusual extensions. It preserves relative paths and copies text scripts and supporting assets byte for byte. Choose a new output directory outside the input tree, with an existing parent. An unreadable chunk or a symbolic link inside the tree reports the input path and discards the partial output. The JSON summary counts files in `total`, `succeeded`, `copied` and `failed`. Recovered files in the tree remain Lua source.

## Round-trip samples

```sh
cargo run --release -- --roundtrip scripts -o roundtrip.jsonl
```

Use a report path outside the input tree. The report remains available when `--require-identical` fails. For source input, `binary_identical` is `null` because the original input has no serialized chunk. For bytecode from a file or stdin, each report row records the Lua dialect, the compiler, whether decoding and re-encoding reproduced the input bytes, and whether recompiling the reconstructed source reproduced the executable structure. The executable comparison ignores debug metadata and checks function signatures, instructions, constants and child prototypes. It also checks upvalue bindings starting in Lua 5.2 and capture kinds starting in Lua 5.4. Add `--require-identical` to make any executable difference fail the command. A chunk using a different Lua number model receives its own status.

Patch releases can emit different instructions for the same expression. One example is `value and true or false` on Lua 5.1.2 and 5.1.5.

```sh
target/release/deluac -O0 --roundtrip --roundtrip-details \
  --lua-version 5.1.2 --luac /path/to/lua-5.1.2/src/luac /path/to/compiled-scripts > roundtrip-5.1.2.jsonl
target/release/deluac --roundtrip --lua-version 5.2.4 scripts52 > roundtrip-5.2.4.jsonl
target/release/deluac --roundtrip --lua-version 5.3.6 scripts53 > roundtrip-5.3.6.jsonl
target/release/deluac --roundtrip --lua-version 5.4.9 scripts54 > roundtrip-5.4.9.jsonl
target/release/deluac --roundtrip --lua-version 5.5.1 scripts55 > roundtrip-5.5.1.jsonl
```

Two extra diagnostics apply to Lua 5.1. The `unreachable_suffix_only` field identifies differences confined to code that control flow cannot reach. The `boolean_coercion_only` field identifies chunks whose differing instructions normalize to the same boolean conversion and matching branch destinations. With `--roundtrip-details`, the same field identifies individual prototypes. These results still have status `different` and fail `--require-identical`.

The `reference_layout_only` field identifies chunks whose instructions agree after resolving constant operands by value and matching upvalue slots through their closure bindings. Register operands, instruction boundaries, jump targets, prototype order, and the number model must agree. Debug metadata and unreferenced constants are outside this comparison. These chunks retain status `different` for `--require-identical`.

Use `--roundtrip-details` to locate differences by prototype path. Paths such as `main.0.2` use zero-based child indices, as in the disassembly. Each entry gives the first differing instruction word or constant index, both sizes, and both signatures in the order upvalues, parameters, vararg flags, and stack slots. For Lua 5.2 and 5.3, `binding_index` gives the first differing upvalue descriptor. A change in the number of child functions appears on their parent.

Add `--compare-ir` to include an `ir` field with indexed and resolved comparisons of the renderer input. The resolved comparison looks up constants by value and skips stack ceilings and `CLOSE` instruction addresses. Both comparisons preserve register numbers, scopes and captures. `first_difference` gives the first prototype that differs in the resolved comparison.

At `-O3`, `--roundtrip` adds two fields to each successfully recompiled row. All prototype IDs use the zero-based numbering from `--list-protos`.

- `block_prototypes` lists functions that needed the block interpreter. An empty list means every function was structured.
- `readability` counts `prototypes` and rendered `source_lines`. Its `layout_required` array lists functions that needed layout preservation for scope or object lifetimes. `layout_retries` lists attempts to preserve releases, recover structured code or avoid extra tables for captured locals. A retry can still end in `block_prototypes`. The counts of `assignments`, `parallel_assignments`, `branches` and `discarded_tests` describe the statements before formatting. A discarded test has no remaining branch or jump, though evaluating it can still have effects.

A `different` result can be intentional at this level. Line counts help compare outputs. Recompilation alone cannot establish behavioral equivalence.

Add `--solve` at `-O0` to search layout choices with the selected compiler. The renderer can keep a computed field receiver in a local, combine staged stores into a parallel assignment, or return a short-circuit expression that shares a fallback. It can also move a terminal return inside a loop or scope temporary locals so a later declaration can reuse their registers. It tries combinations of layout choices within each function, starting with the fewest changes. The solver uses up to 32 additional compilations per chunk. A partial match that preserves earlier exact matches can guide the next attempt. The solver emits a changed function only when its bytecode, its nested functions and all enclosing functions match. This lets independent functions improve while preserving the bindings of unverified closures. Roundtrip reports include the number of attempts and whether the search found a new form that matches every prototype.

```sh
target/release/deluac -O0 --solve \
  --luac /path/to/lua-5.1.2/src/luac script.luac > recovered.lua
```

To run the bytecode produced from the recovered source, write it to a new tree.

```sh
cargo run --release -- --roundtrip --roundtrip-details \
  --recompiled-dir recompiled scripts > roundtrip.jsonl
```

The export preserves each original chunk's serialized layout and copies accompanying files byte for byte. If the compiler uses a different Lua number model or a chunk cannot fit its original layout, the export reports the error and removes the partial tree.

## What's new in 0.6.3

- At `-O3`, supply [Lua API declarations](#name-values-with-api-declarations) with `--header` to name arguments and results in stripped code. The renderer follows typed receivers through both `reader:seek(start)` and `reader.scan(prefix)`. Rust callers can reuse a parsed `deluac::Header` with `deluac::decompile_with_header`.
- [Readable output](#optimization-and-verification) distinguishes repeated calls from multiple results. Two calls to `reader:GetEntry()` can produce `entry_a1, entry_a2` and `entry_b1, entry_b2`. Unused parameters can get names like `_arg1` while keeping their position.
- Early returns reduce nesting, and boolean conversions can use `value and true or false` when Lua preserves the result.
- The CLI rejects an output path that would overwrite a declaration file.

## What's new in 0.6.2

- [Readable output](#optimization-and-verification) (`-O3`) uses earlier assignments to simplify conditions and remove redundant writes. For example, after `opts = opts or {}`, a test of `opts and opts.normalize` can become `opts.normalize`.
- Consecutive branches that test the same stable local can share one `if`. A loop can move its exit test into a `while` condition or return the first matching value directly.
- More table constructors replace generated helpers. In `{ f(x) or 0, (f(y)) }`, the parentheses keep exactly one result from the final call.
- Both `-O0` and `-O3` fix cases where short-circuit expressions changed the result on Lua 5.1.2 or a field lookup changed which objects a callback could observe. Loop reconstruction also distinguishes Lua 5.5 `break` instructions from jumps past a branch.

## What's new in 0.6.1

- [Readable output](#optimization-and-verification) (`-O3`) combines branches with common actions, folds first assignments into local declarations and recovers more loop headers and method calls. It keeps separate locals when a closure or callback can observe their lifetime.
- Stripped chunks get names inferred from how the code uses counters, indexes, callbacks, accessors and tables. Debug names can follow distinct bindings that reuse the same slot.
- The default `-O0` mode preserves more bytecode details, including explicit copies of table keys and the scope of captured locals across loop exits.
- Inspect the readable pass with `-O3 --dump-pass readable` and review the `readability` fields in `--roundtrip -O3` reports. Rust callers can use `deluac::inspection::Normalized::lift` and `Structured::statistics` to inspect a recovered function tree before rendering.

## What's new in 0.6.0

**Breaking CLI changes.** Pass a bytecode file directly to recover Lua source. Use `--disassemble` for the instruction listing. The `--source` option now takes Lua text for compilation. Directory output uses `-o/--output`. See the [migration examples](#migrating-from-the-050-cli).

- Read from stdin, write to stdout or a file, request JSON, and process directories in parallel.
- [Inspect functions and passes](#inspect-functions-and-passes) with prototype IDs, stage dumps and timings. The SDK exposes the same IDs through `Chunk::prototypes` and the analysis stages through `deluac::inspection`.
- [Customize recovered Lua](#customize-recovered-lua) with CLI presets or use `deluac::decompile_with_options` to control formatting, naming, encoding and optimization from Rust.
- Build a [standalone WebAssembly module](#typescript-and-webassembly) from the SDK with `wasm-api`. The default Rust library still builds for WebAssembly without enabling this feature.

## What's new in 0.5.0

The [workspace](#workspace) now provides a Rust SDK, three independent libraries and the CLI. The command remains `deluac`. Rust callers should [review feature flags and error handling](#migrating-rust-code).

- [`deluac`](https://crates.io/crates/deluac) is the library-only SDK. Use `deluac::decompile` to recover source in one call, or enable individual capabilities with Cargo features.
- [`deluac-core`](https://crates.io/crates/deluac-core) decodes and re-encodes bytecode, converts layouts and reports global reads and writes. It builds for WebAssembly. Compatible layouts can borrow the original bytes.
- [`deluac-decompiler`](https://crates.io/crates/deluac-decompiler) reconstructs source in pure Rust. Pass a compiler callback for verification or round-trip search.
- [`deluac-vm`](https://crates.io/crates/deluac-vm) prepares cacheable Lua 5.1 bytecode from source or trusted chunks. Optional upvalue name repair fills missing slots in nested functions and preserves existing names.
- [`deluac-cli`](https://crates.io/crates/deluac-cli) provides the command and selects verification compilers automatically.

The three libraries expose typed errors. Callers can inspect decode offsets, instruction positions and solver failures without parsing diagnostic text.

## What's new in 0.4.2

You can now [choose Lua versions with Cargo features](#choosing-lua-versions-at-build-time). All five dialects remain enabled by default. Builds without `lua51` skip the bundled compiler and its C toolchain. Rust callers can check `LuaVersion::ENABLED` or `version.is_enabled()`.

Source reconstruction now preserves calls whose results an assignment discards, the lifetimes of values held in weak tables, and the points where jumps and loop exits close captured locals. It also recovers checked global declarations in Lua 5.5 and keeps simple one-line functions on one line when debug information allows.

The new [official Lua test corpus](tests/corpus/official/README.md) covers 170 source and compiler pairs across six releases. All 170 pairs and all 62,827 LuaRocks pairs reproduced the original executable bytecode in both debug and stripped builds at `-O0` without `--solve`.

## What's fixed in 0.4.1

Closures in Lua 5.2 through 5.5 loops could read the wrong value when a `goto` skipped the end of a local's scope or shared an exit with a `break`. The decompiler now preserves which locals each path closes and which values stay visible after a label.

`--solve` can still use partial matches to guide its search. It now returns a changed function only when that function, its nested functions and its enclosing functions all match the original bytecode. This prevents a matching closure from reading the wrong local in a rewritten parent.

## What's new in 0.4.0

Version 0.4.0 adds Lua 5.4 and 5.5 chunk decoding and encoding, instruction listings, source reconstruction and round-trip verification. The decompiler can recover `<close>` locals in both versions, plus global declarations and vararg tables in Lua 5.5. It also tracks local lifetimes, short-circuit expressions and loop exits more accurately across all supported versions.

To verify Lua 5.4 or 5.5 output, install `luac5.4` or `luac5.5` on `PATH`, or point `--luac` at the compiler that produced the chunk. The bundled compiler remains Lua 5.1.5.

The default settings reproduced the executable bytecode for all 62,827 combinations of a LuaRocks source and a compiler that accepted it. That covers 125,654 debug and stripped chunks across six compiler releases without `--solve`. Eight of the 10,600 distinct sources failed to compile on every release and remain in their packages.

## Upgrading from 0.3.0

Rust callers matching `LuaVersion` exhaustively must handle `Lua54` and `Lua55`. Two fields have been added to `Function`. Use an empty vector for each when constructing earlier dialects.

- `upvalue_kinds` stores one byte per binding in Lua 5.4 and 5.5, including stripped functions.
- `line_anchors` records the instruction positions of absolute entries in a compressed line table. `lines` still contains decoded line numbers. Preserve the anchors when re-encoding a decoded chunk.

## What's new in 0.3.0

Version 0.3.0 adds Lua 5.3 disassembly, source reconstruction and round-trip verification. It preserves integer and floating-point constants, long strings, integer division and bitwise operations. You can process Lua 5.1, 5.2 and 5.3 chunks in one directory. To verify Lua 5.3.6 output, install `luac5.3` and use `--lua-version 5.3.6`, or supply a matching compiler with `--luac`.

The decompiler translates each dialect's instructions into a shared representation. The [dialect guide](PASSES.md#lua-dialects) explains which differences affect decoding, compiler behavior and source syntax.

## Upgrading from 0.2.1

`Chunk::decode` fills in the dialect and number model from the binary header. Callers constructing Rust values directly need to update struct literals and exhaustive matches.

- Handle `LuaVersion::Lua53` in exhaustive matches. Set `Function.version` to the same `LuaVersion` on the root and its children. Both `Lua52` and `Lua53` store `Some(bindings)`, even for functions without upvalues.
- Set `Layout.integer` to `None` for Lua 5.1 and 5.2. Lua 5.3 uses `Some(4)` or `Some(8)` for the integer width, with `integral` set to `false`. The independent float width stays in `number`.
- Handle `Constant::Integer(i64)` and `Constant::LongString(Vec<u8>)` alongside the existing variants. `Constant::as_string()` returns the bytes including the terminating zero for both string tags.

The bundled VM runs Lua 5.1. Rust callers can use `render_source` for any supported dialect and `write_verified_source` with the chunk produced by their matching compiler.

## What's new in 0.2.1

The decompiler preserves evaluation order more reliably across short-circuit expressions, calls, returns and parallel assignments. It also tracks when loops can reuse a register and when a closure still needs its value. The CLI and public Rust API are unchanged from 0.2.0.

## Upgrading from 0.1

Version 0.2 adds Lua 5.2 decoding, disassembly and source reconstruction. Use `--lua-version` to select the compiler release for verification. The bundled VM still runs Lua 5.1 bytecode.

Rust callers that construct `deluac::func::Function` directly must now supply `bindings`. Use `None` for Lua 5.1 and `Some(bindings)` for Lua 5.2, including `Some(Vec::new())` for a Lua 5.2 function with no upvalues. `Chunk::decode` fills this field automatically. Use `Chunk::version()` or `Function::version()` to inspect the dialect.

## Regression corpus

Select a corpus by name.

```sh
bun tests/corpus/run.ts luarocks
bun tests/corpus/run.ts official
bun tests/corpus/run.ts generated
bun tests/corpus/run.ts fixtures
bun tests/corpus/run.ts all
```

- `luarocks` covers 10,600 distinct Lua sources from 370 releases. Each compiler checks every source it accepts. The six compilers share 10,221 sources for direct comparisons. [Package releases, compatibility and results](tests/corpus/samples/README.md)
- `official` requires exact executable bytecode for all 170 source and compiler pairs in five [official Lua test suites](https://www.lua.org/tests/). The runner downloads the selected archives on first use and verifies their SHA-256 checksums on every run. [Compiler mapping, offline use and results](tests/corpus/official/README.md)
- `generated` compiles 4,790 generated Lua sources. Pass `--seed` with a 32-bit unsigned integer to run a separate set of 1,500 assignment programs. [Generated corpus and seeded checks](tests/corpus/generated/README.md)
- `fixtures` runs the Rust round-trip and readable integration tests with the bundled compiler, including runtime and solver checks for the 1,139 operand and replay cases. [Fixture sources](tests/corpus/fixtures)
- `all` runs these four corpora and checks each against its own expectations.

Each source counts once. In the default check, both the debug and stripped builds must reproduce the executable bytecode when recompiled by the same release. For example, `3000(+10)/3100` means 3,000 sources matched on the first attempt and `--solve` recovered another 10. A zero gain is omitted. The denominator includes only sources accepted by the selected compiler. This tests round trips within each release. Programs that compile on several versions can still behave differently between them.

Use `--readable` to check `-O3` separately. Every chunk must serialize losslessly, recompile and recover structured code for every function. The `-readable.jsonl` reports include the counts above. The fixed generated suite also checks specific simplifications in both builds. Only the generated suites run the original and recompiled chunks on the same interpreter to compare [observable behavior](tests/corpus/generated/README.md#readable-output). LuaRocks, official suites and external bytecode are never executed by this check.

`luarocks`, `official` and `all` run Lua 5.1.2, 5.1.5, 5.2.4, 5.3.6, 5.4.9 and 5.5.1 by default. The runner checks `luac5.1.2`, `luac5.1`, `luac5.2`, `luac5.3`, `luac5.4` and `luac5.5` on `PATH` before starting. Select a single release with `--lua-version` or pass its executable with `--luac`. The standalone `generated` run defaults to Lua 5.1.5 and accepts `--lua-version all`. [Official Lua source releases](https://www.lua.org/ftp/)

Reports in `target/corpus/` retain one JSON row per chunk. The LuaRocks and generated reports for Lua 5.1.5 retain `luarocks.jsonl` and `generated.jsonl`. Official reports always include the compiler release, for example `official-5.1.5.jsonl`. Add `--solve` for a separate `-solved.jsonl` report. Each variant has to pass binary serialization, recompilation and the regression checks for differing prototypes and difference counts.

```sh
bun tests/corpus/run.ts luarocks --lua-version 5.1.2 --luac /path/to/lua-5.1.2/src/luac
bun tests/corpus/run.ts luarocks --lua-version all
bun tests/corpus/run.ts generated --lua-version 5.2.4 --solve
bun tests/corpus/run.ts generated --lua-version all --readable
```

Run `cargo test --test lua52 -- --include-ignored` to execute the Lua 5.2 runtime checks with stock `lua5.2` and `luac5.2`. Set `LUA52` and `LUAC52` to override the paths. For Lua 5.3.6, run `cargo test --test lua53 -- --include-ignored` with `lua5.3` and `luac5.3`, or set `LUA53` and `LUAC53`.

Run `cargo test --test lua54_55 -- --include-ignored` with `lua5.4`, `luac5.4`, `lua5.5` and `luac5.5` on `PATH`. The corresponding overrides are `LUA54`, `LUAC54`, `LUA55` and `LUAC55`. The VM checks execute locally authored programs, including cleanup on errors, arithmetic metamethod order, captured loop variables and named varargs.

Store Lua source when it reproduces the case with the corpus compiler. This keeps samples readable and lets the runner build both debug and stripped variants. Store original bytecode when a regression depends on a specific compiler output or serialized layout. LuaRocks samples use Lua source.

The `bytecode` corpus takes an existing compiled chunk or directory of chunks. Use the compiler release that produced the inputs. The default report is `target/corpus/external.jsonl`.

```sh
bun tests/corpus/run.ts bytecode /path/to/compiled-scripts --luac /path/to/luac
bun tests/corpus/run.ts bytecode /path/to/compiled-scripts --luac /path/to/luac \
  --baseline target/corpus/external.jsonl
```

Compare reports for the same inputs and compiler. A comparison checks that the chunk paths match and writes `target/corpus/external-current.jsonl`. Store local fixture copies and baselines under the Git-ignored `tests/corpus/private/` directory. The runner also accepts an extraction directory directly.

## Helper tools

Summarize a round-trip report or compare two reports that cover the same chunk paths. The comparison shows exact-bytecode gains and losses, new differing prototypes when both reports use `--roundtrip-details`, and IR changes when both include `--compare-ir`. Use the same compiler and options when checking a decompiler change.

```sh
bun tools/roundtrip-report.ts roundtrip.jsonl
bun tools/roundtrip-report.ts before.jsonl after.jsonl
```

Compare runtime traces with a Lua exercise that loads the input path from `arg[1]` and prints the observed results. The helper runs each input in a separate Lua process and compares stdout byte for byte. Pass `--lua PROGRAM` to choose the interpreter. For a batch, pass both input directories and `--paths FILE` with one shared relative path per line.

```sh
bun tools/compare-runtime.ts exercise.lua original.luac recovered.lua
```

## Runtime fixtures

The iteration-local sample checks that a temporary introduced inside a loop stays in the loop even when a later assignment reuses its register. It compares the original register assignments and verifies that callbacks retain the shared value of a local captured across iterations. [Sample source](tests/corpus/fixtures/iteration_locals.lua)

```sh
cargo test
```

The tests compile small Lua programs with the bundled Lua 5.1 compiler and execute the original bytecode and recovered source in separate VMs. The [sample programs](tests/corpus/fixtures) cover short-circuit guards, branches that share an exit, unreachable statements and exits from nested loops. The [test harness](tests/roundtrip.rs) checks call order, return values and the expected source constructs. It also reconstructs each sample with debug names stripped and with an alternate serialized layout.

The grouped guard sample uses callbacks that read the same state more than once. Its tests vary the values returned by successive getter calls. The harness also compares the call trace for every way to group five predicates with `and` and `or`, and checks the operand order seen by Lua comparison metamethods. [Sample source](tests/corpus/fixtures/grouped_guards.lua)

When a stripped local holds a predicate result, the renderer can name it from the call. For example, `IsServiceReady()` yields `isServiceReady` and `UI_IsDrawerOpen()` yields `uiIsDrawerOpen`. The original value and its Lua type are preserved. A register reused for different predicates keeps a neutral name. [Local name sample](tests/corpus/fixtures/local_names.lua)

The return guard sample distinguishes truth tests from expressions whose callers observe the result type. For example, `a < b and b < c` already returns a boolean. A field lookup can return a string or nil, so a function returning its truth value can use `return row.flag and true or false`. [Sample source](tests/corpus/fixtures/return_guards.lua)

The numeric sample checks signed constants in table keys, loops and powers, including the different results of `(-x) ^ -2` and `-x ^ -2`. The harness also reconstructs four-byte and eight-byte floating-point constants in both byte orders and checks their values in Lua. [Sample source](tests/corpus/fixtures/numeric_literals.lua)

The closure sample exercises callbacks after their creating function or loop has finished. It checks that sibling callbacks see each other's writes, including `false` and `nil`, and that separate iterations retain independent values. The decompiler uses lexical locals for proven branch and loop lifetimes. Where a close can change the binding on just one control-flow path, a one-element Lua table tracks the shared value. [Sample source](tests/corpus/fixtures/captured_locals.lua)

The value-choice sample covers expressions such as `enabled and task.startTime or task.endTime`. The tests check which fields and functions Lua evaluates, which operand it returns, and how many values reach the caller. They also exercise all 224 ways to group five operands with `and` and `or` in both branch and return expressions. [Sample source](tests/corpus/fixtures/value_choices.lua)

The boolean branch sample checks which paths return a strict boolean and which preserve a selected value, including nil. A guarded loop checks method lookup order, how often the receiver is evaluated, and how many arguments reach the method. The vararg case captures the Lua 5.1 implicit argument table and checks its identity, length and nil entries. [Sample source](tests/corpus/fixtures/boolean_branches.lua)

To cover another reconstruction pattern, add a Lua sample, exercise both sides of its branches, and assert the source construct a reader should see.

The forward-join sample follows guards whose paths return different Lua values, build a table, or return early. Its loops remove adjacent rows and wrap indices across multiple iterations. The harness checks which field reads and callbacks occur on each path. [Sample source](tests/corpus/fixtures/forward_joins.lua)

The harness also generates functions that capture locals on both sides of register 128 and a table initializer with over 12,000 instructions. These exercise the register tracking and branch analysis on the same alternate serialized layouts as the smaller samples.

The callback options sample creates two entries with callbacks and passes positional arguments that include nil. The table tests also compare Lua 5.1 iteration order for keyed records and check when a positional value is read relative to a later named field. [Callback options sample](tests/corpus/fixtures/callback_options.lua)

The loop-exit sample checks which rows an iterator visits before a forwarded `break` and which code runs after the loop. A generated 300-event dispatcher checks the first, middle, last and unmatched cases, including callbacks that return `nil` or `false`. [Loop-exit sample](tests/corpus/fixtures/loop_exits.lua)

For stripped generic loops, the renderer uses `index, item` for `ipairs` and `key, value` for `pairs` when those names are available. An unused result can appear as `_` in its original position. The iterator sample covers nested callbacks, a three-result custom iterator, globals named `_` and `item`, and the names recorded in a chunk with debug information. [Iterator sample](tests/corpus/fixtures/iterator_bindings.lua)

Lua 5.1 can clear an upvalue by copying a fresh stack slot into it. The decompiler renders that assignment as `saved = nil`. The sample also checks conditional writes, captured locals, the implicit vararg table and trailing nil return values. [Initial nil sample](tests/corpus/fixtures/initial_nil.lua)
