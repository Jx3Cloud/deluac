# Official Lua test suites

```sh
bun tests/corpus/run.ts official
bun tests/corpus/run.ts official --solve
bun tests/corpus/run.ts official --lua-version 5.2.4 --luac /path/to/luac
```

The runner selects the [Lua test suite](https://www.lua.org/tests/) for each compiler, using the closest published patch in the same version line when necessary. Both Lua 5.1 compilers use the same archive. The five archives contain 146 Lua files, giving 170 source and compiler pairs and 340 chunks per run.

| Compiler | Test archive | Exact sources | Known differences |
| --- | --- | ---: | --- |
| Lua 5.1.2 | [lua5.1-tests.tar.gz](https://www.lua.org/tests/lua5.1-tests.tar.gz) | `24/24` | [5.1.2](known-differences-5.1.2.json) |
| Lua 5.1.5 | [lua5.1-tests.tar.gz](https://www.lua.org/tests/lua5.1-tests.tar.gz) | `24/24` | [5.1.5](known-differences-5.1.5.json) |
| Lua 5.2.4 | [lua-5.2.2-tests.tar.gz](https://www.lua.org/tests/lua-5.2.2-tests.tar.gz) | `27/27` | [5.2.4](known-differences-5.2.4.json) |
| Lua 5.3.6 | [lua-5.3.4-tests.tar.gz](https://www.lua.org/tests/lua-5.3.4-tests.tar.gz) | `28/28` | [5.3.6](known-differences-5.3.6.json) |
| Lua 5.4.9 | [lua-5.4.9-tests.tar.gz](https://www.lua.org/tests/lua-5.4.9-tests.tar.gz) | `33/33` | [5.4.9](known-differences-5.4.9.json) |
| Lua 5.5.1 | [lua-5.5.1-tests.tar.gz](https://www.lua.org/tests/lua-5.5.1-tests.tar.gz) | `34/34` | [5.5.1](known-differences-5.5.1.json) |

All 170 source and compiler pairs match at `-O0` without `--solve`. Each source counts once per compiler, and both the debug and stripped chunks must reproduce the original executable bytecode. The runner checks byte-for-byte serialization and recompilation for all 340 chunks. The six difference lists are empty, so a difference in either variant fails the run.

This corpus compiles every `.lua` file, including `all.lua`, individually. It does not execute the scripts, compile the C test modules or extract snippets created at runtime. Executable bytecode comparisons exclude debug metadata. For example, Lua’s `debug.getinfo` can observe whether a call shares its function’s definition line. The renderer preserves that relationship for simple one-line functions when the prototype records the line range. Absolute line numbers can still change. See [Lua’s test instructions](https://www.lua.org/tests/) for the separate interpreter checks.

## Cache and reports

The first run downloads the selected archives into `target/corpus/official/`. For offline use, place the original archives there under the names shown above. The runner verifies the [pinned SHA-256 checksums](suites.ts) before reading either a download or a cache hit. Replace a corrupt archive or remove it to download a fresh copy. Lua distributes the tests under the [Lua license](https://www.lua.org/license.html).

Source bytes are copied unchanged into a temporary directory and removed after the run. Reports remain in `target/corpus/official-<compiler>.jsonl` and `target/corpus/official-<compiler>-solved.jsonl`. The cache, extracted files and reports stay outside Git and the published crate.
