# Generated Lua regression corpus

```sh
bun tests/corpus/run.ts generated
```

The generator produces 4,737 cases that vary short-circuit guards, assignments, call frames, captures, loop exits, table constructor boundaries, expressions, lexical scopes, and open results. The runner compiles them with and without debug information for 9,474 chunks. It compares against the [generated baseline](known-differences.json) and writes `target/corpus/generated.jsonl`.

| Compiler | Exact by default | Exact with `--solve` |
| --- | ---: | ---: |
| Lua 5.1.2 | 9,474 | 9,474 |
| Lua 5.1.5 | 9,474 | 9,474 |
| Lua 5.2.4 | 9,474 | 9,474 |

All three baselines are empty. Every chunk must decode and serialize byte for byte and reproduce the executable bytecode on recompilation. The runner checks the [Lua 5.1.2 overrides](known-differences-5.1.2.json) and the [Lua 5.2.4 baseline](known-differences-5.2.4.json) separately.
