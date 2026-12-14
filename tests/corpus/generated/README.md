# Generated Lua regression corpus

```sh
bun tests/corpus/run.ts generated
```

The generator produces 4,737 cases that vary short-circuit guards, assignments, call frames, captures, loop exits, table constructor boundaries, expressions, lexical scopes, and open results. The runner compiles each source with and without debug information. A source matches only when both builds match. The JSON report retains all 9,474 chunk rows. It compares against the [generated baseline](known-differences.json) and writes `target/corpus/generated.jsonl`.

| Compiler | Exact by default | Exact with `--solve` |
| --- | ---: | ---: |
| Lua 5.1.2 | 4,737 | 4,737 |
| Lua 5.1.5 | 4,737 | 4,737 |
| Lua 5.2.4 | 4,737 | 4,737 |
| Lua 5.3.6 | 4,737 | 4,737 |

All four baselines are empty. Every chunk must decode and serialize byte for byte and reproduce the executable bytecode on recompilation. The runner checks the [Lua 5.1.2 overrides](known-differences-5.1.2.json), [Lua 5.2.4 baseline](known-differences-5.2.4.json) and [Lua 5.3.6 baseline](known-differences-5.3.6.json) separately.

## Seeded assignment checks

Choose a decimal seed from 0 through 4294967295 to try another set of assignments. Use the same seed on each compiler to compare the same programs.

```sh
bun tests/corpus/run.ts generated --seed 20261214 --lua-version all
bun tests/corpus/run.ts generated --seed 20261214 --lua-version all --solve
```

The [assignment generator](assignments.ts) produces 1,500 distinct programs per seed. It varies the number of destinations, address expressions, short-circuit choices, calls, missing operands, varargs and surrounding scopes. Each compiler must reproduce all 3,000 debug and stripped chunks exactly. The fixed suite and its reports stay unchanged.

Seeded reports use `target/corpus/assignments-<seed>.jsonl` for Lua 5.1.5. The other compilers append `-5.1.2`, `-5.2.4` or `-5.3.6` before the extension. Runs with `--solve` append `-solved`.

The last number in a report path is the one-based program number. To print program 53 for the seed above, run

```sh
bun -e 'import { assignmentSamples } from "./tests/corpus/generated/assignments"; console.log(Array.from(assignmentSamples(20261214))[52].source)'
```
