# Generated Lua regression corpus

```sh
bun tests/corpus/run.ts generated
```

The generator produces 4,790 cases that vary short-circuit guards, assignments, call frames, captures, loop exits, table constructor boundaries, expressions, lexical scopes, and open results. The runner compiles each source with and without debug information. A source matches only when both builds match. The JSON report retains all 9,580 chunk rows. It compares against the [generated baseline](known-differences.json) and writes `target/corpus/generated.jsonl`.

| Compiler | Exact sources | Baseline |
| --- | ---: | --- |
| Lua 5.1.2 | `4790/4790` | [5.1.2](known-differences-5.1.2.json) |
| Lua 5.1.5 | `4790/4790` | [5.1.5](known-differences.json) |
| Lua 5.2.4 | `4790/4790` | [5.2.4](known-differences-5.2.4.json) |
| Lua 5.3.6 | `4790/4790` | [5.3.6](known-differences-5.3.6.json) |
| Lua 5.4.9 | `4790/4790` | [5.4.9](known-differences-5.4.9.json) |
| Lua 5.5.1 | `4790/4790` | [5.5.1](known-differences-5.5.1.json) |

All six baselines are empty. Every chunk must decode and serialize byte for byte and reproduce the executable bytecode on recompilation. Each compiler already matches every case without `--solve`.

## Readable output

`--readable` checks both builds of each source at `-O3`. It accepts different executable instructions, requires a structured body for every prototype and compares the original and recompiled programs on the same Lua release. Each run writes a separate `-readable.jsonl` report.

The fixed suite includes 53 [readability examples](readable.ts). For each build the runner checks upper bounds on conditional arms, discarded tests and assignments where applicable. The cases include skipped alternatives, mutually exclusive and independent calls, boolean and open returns, locals captured after initialization, scalar results assigned on different paths, early loop exits and method receivers. They also exercise empty strings, numeric subtypes, nullable choices and a shared assignment after an observable test. Selected examples must keep a parallel assignment. These small programs must also structure without preserving the register layout or retrying. This catches regressions such as leaving a redundant branch around identical returns, even when both versions compute the same answer.

```sh
bun tests/corpus/run.ts generated --lua-version all --readable
bun tests/corpus/run.ts generated --seed 5362026 --lua-version all --readable
bun tests/corpus/run.ts generated --lua-version 5.1.2 --readable --luac /path/to/luac --lua /path/to/lua
```

The runner checks the interpreter's patch version. It looks for `lua` next to an unversioned `luac` or uses the matching versioned command on `PATH`. For a single release you can select the interpreter with `--lua`.

[The Lua runner](exercise.lua) supplies fresh inputs and callbacks for each generated family. Four scenarios include `nil`, `false`, `0` and a positive number. Traces record return counts and values, call and store order, captured state, object identity and table contents. Collection happens between batches to keep closure caching consistent. The separate stock VM tests cover weak references with normal garbage collection.

These comparisons cover the exercised paths. They do not establish equivalence for arbitrary inputs, debug metadata, garbage collection timing or table iteration order. Only trusted programs produced by the two generators are passed to this runner.

## Seeded assignment checks

Choose a decimal seed from 0 through 4294967295 to try another set of assignments. Use the same seed on each compiler to compare the same programs.

```sh
bun tests/corpus/run.ts generated --seed 20261214 --lua-version all
bun tests/corpus/run.ts generated --seed 20261214 --lua-version all --solve
```

The [assignment generator](assignments.ts) produces 1,500 distinct programs per seed. It varies the number of destinations, address expressions, short-circuit choices, calls, missing operands, varargs and surrounding scopes. Each compiler must reproduce all 3,000 debug and stripped chunks exactly. The fixed suite and its reports stay unchanged.

Seeded reports use `target/corpus/assignments-<seed>.jsonl` for Lua 5.1.5. Other releases include the full version before the extension, for example `assignments-20261214-5.5.1.jsonl`. Runs with `--solve` append `-solved`.

The last number in a report path is the one-based program number. To print program 53 for the seed above, run

```sh
bun -e 'import { assignmentSamples } from "./tests/corpus/generated/assignments"; console.log(Array.from(assignmentSamples(20261214))[52].source)'
```
