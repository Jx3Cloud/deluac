# LuaRocks regression samples

The corpus contains **10,600 distinct Lua sources** in 10,660 files from 370 LuaRocks releases.
We treat the 10,000-source target as a minimum and add whole releases. Each package keeps its
`.lua` modules, runtime files and upstream notices together. The collection excludes unrelated
development files, examples, test suites and separate dependencies. The runner never installs
the rocks or executes their code.

Copies belong to their packages even when the bytes are identical. The runner sorts paths,
hashes the original bytes with SHA-256 and tests the first path for each distinct source.
The other 60 copies remain in their original package directories.

## Round-trip results

Each compiler builds every source it accepts with and without debug information. Each build
is decompiled and recompiled with the same release. Both must match for the source to count.
In `3000(+10)/3100`, 3,000 sources matched by default and `--solve` recovered 10 more.
The common set compares the same inputs across all six compilers.

| Compiler | All accepted sources | Common set | Baseline |
| --- | ---: | ---: | --- |
| Lua 5.1.2 | `10325/10325` | `10221/10221` | [5.1.2](known-differences-5.1.2.json) |
| Lua 5.1.5 | `10325/10325` | `10221/10221` | [5.1.5](known-differences.json) |
| Lua 5.2.4 | `10525/10525` | `10221/10221` | [5.2.4](known-differences-5.2.4.json) |
| Lua 5.3.6 | `10576/10576` | `10221/10221` | [5.3.6](known-differences-5.3.6.json) |
| Lua 5.4.9 | `10592/10592` | `10221/10221` | [5.4.9](known-differences-5.4.9.json) |
| Lua 5.5.1 | `10484/10484` | `10221/10221` | [5.5.1](known-differences-5.5.1.json) |

All 62,827 accepted combinations of a source and a compiler match by default. The two builds
per combination produce 125,654 chunks. A separate run with `--solve` needed no retries.
Of the 10,600 distinct sources, 10,592 compile on at least one release.

Exact matches require identical function signatures, instructions, constants, child prototypes
and upvalue bindings from Lua 5.2 onward. Lua 5.4 and 5.5 also store capture kinds. The comparison
checks these kinds and ignores debug metadata.
Separately, decoding and serializing every original chunk must reproduce its bytes, including debug
information. The runner rejects new differences in previously exact sources, new differing prototypes
and increased difference counts in either build.

## Compiler compatibility

The [compatibility file](compatibility.json) records which compilers accepted each source outside the
common set. Compilation alone says nothing about the availability of libraries or whether
a program behaves the same across versions.

| Compilers that accept the source | Distinct sources |
| --- | ---: |
| All six | 10,221 |
| 5.1.2, 5.1.5, 5.2.4, 5.3.6 and 5.4.9 | 102 |
| 5.1.2, 5.1.5, 5.3.6, 5.4.9 and 5.5.1 | 2 |
| 5.2.4, 5.3.6, 5.4.9 and 5.5.1 | 199 |
| 5.2.4, 5.3.6 and 5.4.9 | 3 |
| 5.3.6, 5.4.9 and 5.5.1 | 46 |
| 5.3.6 and 5.4.9 | 3 |
| 5.4.9 and 5.5.1 | 16 |
| None | 8 |

The 8 sources that fail to compile on every target stay with their packages and count toward
the inventory. They have no round-trip score. Compatibility can have gaps, so the runner probes
each compiler independently.

Put `luac5.1.2`, `luac5.1` (5.1.5), `luac5.2` (5.2.4), `luac5.3` (5.3.6), `luac5.4` (5.4.9)
and `luac5.5` (5.5.1) on `PATH` and run these commands from the repository root.

```sh
bun tests/corpus/compatibility.ts
bun tests/corpus/run.ts luarocks
bun tests/corpus/run.ts luarocks --solve
```

Use `--lua-version 5.2.4` or another supported release to run just that compiler.
Reports in `target/corpus/` preserve the debug and stripped rows separately.

## Package releases

We selected releases from the union of the LuaRocks [5.1](https://luarocks.org/manifest-5.1),
[5.2](https://luarocks.org/manifest-5.2) and [5.3](https://luarocks.org/manifest-5.3) manifests.
The table records where each release was listed at import time. Those listings never restrict
which compilers test a source. File counts include identical copies within and across packages.

Binaryheap and etlua publish their copyright and license notices in their release READMEs.
Their accompanying files include those notices with the MIT license text. Luacheck's bundled
SHA-1 code retains its own license, including the `lua53_ops.lua` backend.

The published source rocks include files absent from their Git tags. `lua-resty-aws` ships
248 generated Lua modules under `raw-api/`. Their service data comes from the
[AWS SDK for JavaScript v2.751.0](https://github.com/aws/aws-sdk-js/tree/v2.751.0/apis).
Its [license](lua-resty-aws/src/resty/aws/raw-api/LICENSE.txt) and
[notice](lua-resty-aws/src/resty/aws/raw-api/NOTICE.txt) accompany the modules.
`lua-resty-jwt` includes the bundled HMAC module with the
[license notice](lua-resty-jwt/third-party/lua-resty-hmac/LICENSE) from its README.

| LuaRocks release | Listed for Lua | Upstream source | Lua files |
| --- | --- | --- | ---: |
| aerial.nvim 4.0.0-1 | All three | [v4.0.0](https://github.com/stevearc/aerial.nvim/tree/v4.0.0) | 35 |
| ansicolors 1.0.2-3 | All three | `ansicolors.lua` from [v1.0.2](https://github.com/kikito/ansicolors.lua/tree/v1.0.2) | 1 |
| apioak 0.6.1-1 | All three | [v0.6.1](https://github.com/apioak/apioak/tree/v0.6.1) | 78 |
| apisix 2.4-0 | All three | [2.4](https://github.com/apache/apisix/tree/2.4) | 134 |
| argparse 0.7.2-1 | All three | `src/argparse.lua` from [0.7.2](https://github.com/luarocks/argparse/tree/0.7.2) | 1 |
| ascii-ui.nvim 0.30.0-1 | All three | [726bb56375](https://github.com/ascii-ui/ascii-ui.nvim/tree/726bb56375fcc4509516c0706a853ce9bcb69cd3) | 62 |
| auto-session 2.5.1-1 | All three | [v2.5.1](https://github.com/rmagatti/auto-session/tree/v2.5.1) | 9 |
| avante.nvim 0.5.0-1 | 5.1 | [v0.5.0](https://github.com/avante-corp/avante.nvim/tree/v0.5.0) | 117 |
| awesome-ez 0.3.0-2 | All three | [v0.3.0](https://github.com/jcrd/awesome-ez/tree/f0f5dd7930700193ad4042640f33220bcb612402) | 1 |
| awestore 0.3.0-1 | 5.3 | [v0.3.0](https://github.com/K4rakara/awestore/tree/5509786a1d5bc538dcdde027bd07b35bc29b0df1) | 5 |
| banana.nvim 0.3.0-1 | All three | [v0.3.0](https://github.com/CWood-sdf/banana.nvim/tree/c19a5fe8f6ac3522295343b11b94bbca9131a518) | 87 |
| bars.nvim 2.2.0-1 | All three | [v2.2.0](https://github.com/OXY2DEV/bars.nvim/tree/90be6cbe892461378888f34211dce1929197e28e) | 19 |
| base2base 2.0-1 | 5.3 | [v2.0](https://github.com/oploadk/base2base/tree/c8845476fae272f6c2afbbc24278583ad19061d5) | 1 |
| basexx 0.4.1-1 | All three | `lib/basexx.lua` from [v0.4.1](https://github.com/aiq/basexx/tree/v0.4.1) | 1 |
| binaryheap 0.4-1 | All three | `src/binaryheap.lua` from [version_0v4](https://github.com/Tieske/binaryheap.lua/tree/version_0v4) | 1 |
| binarytree 0.0.3-0 | All three | [v0.0.3](https://github.com/Blequi/binarytree/tree/d631b11963b3396b1c5e8998648e45df07285d7f) | 1 |
| binser 0.0-8 | All three | [Source rock](https://luarocks.org/binser-0.0-8.src.rock) | 1 |
| bint 0.5.2-1 | 5.3 | [v0.5.2](https://github.com/edubart/lua-bint/tree/08732ae964cf481a775e2e25740d7669b1146231) | 1 |
| bintrees 1.3-1 | All three | [Source rock](https://luarocks.org/bintrees-1.3-1.src.rock) | 5 |
| bitx32-64 1.1.0-6 | 5.3 | [v1.1.0-6](https://github.com/Joao-Feijao/Lua-Bitx32-64/tree/cc1ef3a55ef7e5d27808c0546d608709c5009c5e) | 5 |
| bk-tree 1.0.3-1 | All three | [v1.0.3](https://github.com/profan/lua-bk-tree/tree/05b999cdc3e2672dc6e74d697c4cb7e70ed4b5fc) | 1 |
| blink.cmp 1.10.2-1 | All three | [v1.10.2](https://github.com/Saghen/blink.cmp/tree/v1.10.2) | 129 |
| busted 2.3.0-1 | All three | [v2.3.0](https://github.com/lunarmodules/busted/tree/v2.3.0) | 50 |
| callbag 0.0.2-1 | All three | [v0.0.2-1](https://github.com/prabirshrestha/lua-callbag/tree/a6097fe7cad2bf711c17ea08b6db746f56d1963d) | 1 |
| candran 1.1.0-1 | All three | [v1.1.0](https://github.com/Reuh/candran/tree/4e05ac93202703016941b0ca95f560014c19c2ae) | 1 |
| casbin 1.46.0-1 | All three | [v1.46.0](https://github.com/casbin/lua-casbin/tree/76375a89739557ded4d3caf56649ab067eed4f18) | 31 |
| cassandra 0.5-7 | All three | [v0.5-7](https://github.com/jbochi/lua-resty-cassandra/tree/c364e7614379fbf48f9ea20ca752d907529a32ce) | 5 |
| catppuccin 0.1.0-1 | All three | [v0.1.0-1](https://github.com/UrNightmaree/catppuccin-lua/tree/v0.1.0-1) | 5 |
| ccc.nvim 2.0.3-1 | All three | [v2.0.3](https://github.com/uga-rosa/ccc.nvim/tree/1283eef5494c092a047baa34ed3e667f3cb2715e) | 83 |
| chain 1.0-1 | 5.2, 5.3 | [v1.0-1](https://github.com/ryanplusplus/chain.lua/tree/ffc5d4bee63089d022bc0df4dad9ddf9f18d719c) | 1 |
| chef.nvim 1.0.2-1 | All three | [v1.0.2](https://github.com/S1M0N38/chef.nvim/tree/4885bd8f566c1ddf1e0153de5a69eabf7d664b0f) | 7 |
| classic 0.1.0-1 | All three | [0.1.0](https://github.com/emartech/classic/tree/64340eaed050304cbded90513ef3167623d4bcbd) | 1 |
| colorbuddy.nvim 1.0.0-1 | All three | [v1.0.0](https://github.com/tjdevries/colorbuddy.nvim/tree/cdb5b0654d3cafe61d2a845e15b2b4b0e78e752a) | 40 |
| colorswatches 0.9.3-1 | 5.2 | [v0.9.3](https://github.com/profburke/colorswatches/tree/4ac77ce86a9e70d57b5fefb7c354b86488c24f1b) | 3 |
| colyseus 0.1.5-1 | All three | [Source rock](https://luarocks.org/colyseus-0.1.5-1.src.rock) | 4 |
| commander.nvim 0.2.0-1 | All three | [v0.2.0](https://github.com/FeiyouG/commander.nvim/tree/20fd55b43179258c434d11fa9af607f7d92b3371) | 16 |
| comment.nvim 0.8.0-1 | All three | [v0.8.0](https://github.com/numToStr/Comment.nvim/tree/e51f2b142d88bb666dcaa77d93a07f4b419aca70) | 8 |
| compat52 0.3-1 | 5.1, 5.2 | [v0.3](https://github.com/hishamhm/lua-compat-5.2/tree/ad22f7e8a6ee2445f3085b572ba925d2561c7359) | 3 |
| compat53 0.15.1-1 | All three | [v0.15.1](https://github.com/lunarmodules/lua-compat-5.3/tree/ad681cb6066fa64f3d8c26ead9413285cad3fe01) | 3 |
| configer 0.3.1-1 | 5.2, 5.3 | [0.3.1](https://github.com/RiskoZoSlovenska/configer/tree/c2d152c798c1679cddeb32968889c5ff3e1a8403) | 1 |
| conform.nvim 9.1.0-1 | All three | [v9.1.0](https://github.com/stevearc/conform.nvim/tree/v9.1.0) | 256 |
| copas 4.12.0-1 | All three | [Source rock](https://luarocks.org/copas-4.12.0-1.src.rock) | 10 |
| copas-async 2.0.0-1 | All three | [Source rock](https://luarocks.org/copas-async-2.0.0-1.src.rock) | 1 |
| copas-sse 0.1.0-1 | All three | [Source rock](https://luarocks.org/copas-sse-0.1.0-1.src.rock) | 2 |
| copilot.lua 3.1.9-1 | All three | [v3.1.9](https://github.com/zbirenbaum/copilot.lua/tree/v3.1.9) | 40 |
| cord.nvim 2.3.29-1 | All three | [71219d5b83](https://github.com/vyfor/cord.nvim/tree/71219d5b83119b8dd240ae2642241088e53bd4a1) | 37 |
| cqueues 20261006.53-0 | 5.3 | [rel-20261006](https://github.com/wahern/cqueues/tree/4820fa05a6dd563578af0ba0067563f60910efd8) | 18 |
| csv 1-1 | All three | [Source rock](https://luarocks.org/csv-1-1.src.rock) | 1 |
| cyan 0.4.1-1 | All three | [v0.4.1](https://github.com/teal-language/cyan/tree/aea513f5a33794fc29daf402d50bab02bd8b071b) | 19 |
| datafile 0.11-1 | All three | [v0.11](https://github.com/hishamhm/datafile/tree/52e43ad0606dd0cfce2133cf23974bbf9c60877d) | 7 |
| dataframe 0.1-1 | 5.1 | [Source rock](https://luarocks.org/dataframe-0.1-1.src.rock) | 1 |
| date 2.2.1-1 | All three | `src/date.lua` from [version_2.2.1](https://github.com/Tieske/date/tree/version_2.2.1) | 1 |
| deque 1.0-1 | All three | [Source rock](https://luarocks.org/deque-1.0-1.src.rock) | 1 |
| dial.nvim 0.5.1-1 | All three | [v0.5.1](https://github.com/monaqa/dial.nvim/tree/f0404ec1f83a03f2c3457e60087c6331d1cbb83f) | 19 |
| diff 8.06.15-2 | All three | [Source rock](https://luarocks.org/diff-8.06.15-2.src.rock) | 1 |
| diskqueue 1.2-1 | 5.3 | [Source rock](https://luarocks.org/diskqueue-1.2-1.src.rock) | 1 |
| distant.nvim 0.1.2-1 | All three | [v0.1.2](https://github.com/chipsenkbeil/distant.nvim/tree/v0.1.2) | 24 |
| djot 0.2.1-1 | All three | [0.2.1](https://github.com/jgm/djot.lua/tree/5970f1cff2fe6b5905ec1cdeab795d5b5b3b8b97) | 9 |
| dkjson 2.11-1 | All three | [dkjson-2.11.lua](https://dkolf.de/dkjson-lua/dkjson-2.11.lua) | 1 |
| donut.nvim 2.2.1-1 | All three | [v2.2.1](https://github.com/NStefan002/donut.nvim/tree/37364149fb32ed6fa6d1b60c6d7f55f3789fa077) | 4 |
| dressing.nvim 3.1.1-1 | All three | [v3.1.1](https://github.com/stevearc/dressing.nvim/tree/v3.1.1) | 14 |
| dumbluaparser 2.3.0-1 | All three | [Source rock](https://luarocks.org/dumbluaparser-2.3.0-1.src.rock) | 1 |
| edgy.nvim 1.10.2-1 | All three | [v1.10.2](https://github.com/folke/edgy.nvim/tree/ebb77fde6f5cb2745431c6c0fe57024f66471728) | 13 |
| editorconfig-core 0.3.0-1 | 5.2, 5.3 | [v0.3.0](https://github.com/editorconfig/editorconfig-core-lua/tree/269ab8889b83f51d0e465bfdfc9cf52b362bdb29) | 1 |
| elixir-tools.nvim 0.18.0-1 | All three | [v0.18.0](https://github.com/elixir-tools/elixir-tools.nvim/tree/b51b48edc668924a6b2f6610f9a0aff34741d20e) | 16 |
| emitter 0.0.3-1 | All three | [0.0.3](https://github.com/aleclarson/lua-emitter/tree/fdd69880ad66824888574c925e10afd0a316fd6b) | 1 |
| enum 0.1.3-1 | All three | [v0.1.3](https://github.com/stefano-m/lua-enum/tree/0e5b613a0eaead1144b8156267097e65a642b396) | 1 |
| etlua 1.3.0-1 | All three | `etlua.lua` from [v1.3.0](https://github.com/leafo/etlua/tree/v1.3.0) | 1 |
| eventemitter 0.1.1-2 | All three | [v0.1.1](https://github.com/moteus/lua-EventEmitter/tree/46810964fa6ab83cf315ef91d64a674856562812) | 2 |
| expadom 0.1.0-1 | All three | [Source rock](https://luarocks.org/expadom-0.1.0-1.src.rock) | 18 |
| fake.nvim 4.1.0-1 | All three | [v4.1.0](https://github.com/Kibadda/fake.nvim/tree/1964d9d202f24db74b4ab55e6024e3a4f961f517) | 11 |
| fakeredis 0.5-1 | All three | [v0.5](https://github.com/catwell/fakeredis/tree/90fcb4c808be78702d677246463c102fbbe75d84) | 1 |
| feedparser 0.71-3 | All three | [0.71](https://github.com/slact/lua-feedparser/tree/f327afd3eda42dae308e423b58fb81f679568ead) | 4 |
| fidget.nvim 1.6.0-1 | All three | [v1.6.0](https://github.com/j-hui/fidget.nvim/tree/v1.6.0) | 20 |
| fifo 0.2-0 | All three | [0.2](https://github.com/daurnimator/fifo.lua/tree/2e627a090f303e6a8f3f707b7e5c858c63da2fea) | 1 |
| flash.nvim 2.1.0-1 | All three | [v2.1.0](https://github.com/folke/flash.nvim/tree/v2.1.0) | 22 |
| flatten.nvim 0.5.1-1 | All three | [v0.5.1](https://github.com/willothy/flatten.nvim/tree/9f0ce3cb13764cd57887cddc652b1a42c4f60828) | 3 |
| fluent 0.2.0-0 | All three | [v0.2.0](https://github.com/alerque/fluent-lua/tree/e1cd4130e460bcd52f9118b7d9f9a72d2e8b902c) | 5 |
| flutter-tools.nvim 3.0.1-1 | All three | [v3.0.1](https://github.com/akinsho/flutter-tools.nvim/tree/0867b346e9a60753080168188c8f1ee6be40b767) | 33 |
| focus.nvim 1.0.2-1 | All three | [v1.0.2](https://github.com/nvim-focus/focus.nvim/tree/4135f976afe5d6e1fe66dff121db9d06643f439f) | 7 |
| fsm 1.1.0-1 | All three | [v1.1.0](https://github.com/unindented/lua-fsm/tree/4cca1037ec916049fd9ee57c3871a8d75f4ebda4) | 1 |
| ftcsv 1.5.0-1 | All three | `ftcsv.lua` from [1.5.0](https://github.com/FourierTransformer/ftcsv/tree/1.5.0) | 1 |
| fugit2.nvim 0.2.1-1 | All three | [v0.2.1](https://github.com/SuperBo/fugit2.nvim/tree/e8b262d3f974a301b9efae98a571e6c9e635ab16) | 35 |
| fun 0.1.3-1 | All three | `fun.lua` from [0.1.3](https://github.com/luafun/luafun/tree/0.1.3) | 1 |
| functional 1.6.0-1 | All three | [v1.6.0](https://github.com/wqferr/functional/tree/5b1b78898b90ab4eefe9f14e3b3a63779904c830) | 1 |
| fzfx.nvim 8.2.6-1 | All three | [fd28aebc11](https://github.com/linrongbin16/fzfx.nvim/tree/fd28aebc11a433ce7f8a914b82c2692de284b4c8) | 76 |
| fzy main-1 | All three | [bda587ae9c](https://github.com/swarn/fzy-lua/tree/bda587ae9c2c2335bbc928671f42885ffef3d98e) | 2 |
| gitsigns.nvim 2.1.0-1 | All three | [a462f416e2ce4744531c6256252dee99a7d34a83](https://github.com/lewis6991/gitsigns.nvim/tree/a462f416e2ce4744531c6256252dee99a7d34a83) | 44 |
| go.nvim 0.11-1 | All three | [v0.11](https://github.com/ray-x/go.nvim/tree/41a18f0c05534c375bafec7ed05cdb409c4abcc6) | 82 |
| graphql 0.0.2-1 | All three | [v0.0.2](https://github.com/bjornbytes/graphql-lua/tree/757b7785033be1471ac023216308c275e668ce72) | 9 |
| grapple.nvim 0.30.0-1 | All three | [v0.30.0](https://github.com/cbochs/grapple.nvim/tree/7aedc261b05a6c030397c4bc26416efbe746ebf1) | 27 |
| grug-far.nvim 1.6.78-1 | All three | [11595bf747edc270bce2069d1020502ad4ae56cf](https://github.com/MagicDuck/grug-far.nvim/tree/11595bf747edc270bce2069d1020502ad4ae56cf) | 78 |
| gruvbox.nvim 2.0.0-1 | All three | [2.0.0](https://github.com/ellisonleao/gruvbox.nvim/tree/2.0.0) | 2 |
| guard.nvim main-1 | All three | [b091ca5421](https://github.com/nvimdev/guard.nvim/tree/b091ca54212223aed213d716ec47a6fdc56500ce) | 11 |
| hardtime.nvim 1.2.0-1 | All three | [v1.2.0](https://github.com/m4xshen/hardtime.nvim/tree/b9a989191b3a97c9316a0efea02341c4cdab845a) | 6 |
| hashids 1.0.6-1 | All three | [v1.0.6](https://github.com/leihog/hashids.lua/tree/ff3c3ddcc16c7d99738c01400a193a73141e9a70) | 1 |
| heaps 1-1 | All three | [Source rock](https://luarocks.org/heaps-1-1.src.rock) | 2 |
| heirline.nvim 1.0.8-1 | All three | [v1.0.8](https://github.com/rebelot/heirline.nvim/tree/v1.0.8) | 8 |
| helpview.nvim 2.2.0-1 | All three | [v2.2.0](https://github.com/OXY2DEV/helpview.nvim/tree/06006b471890f19efeb199ffab5da49a2d624619) | 15 |
| hjson-lua 0.3.0-1 | 5.3 | [Source rock](https://luarocks.org/hjson-lua-0.3.0-1.src.rock) | 4 |
| hlchunk.nvim 1.3.0-1 | All three | [v1.3.0](https://github.com/shellRaining/hlchunk.nvim/tree/d5e45809ed93991ade8e10e4f706cd7699b17430) | 28 |
| howl 1.0-1 | 5.2, 5.3 | [Source rock](https://luarocks.org/howl-1.0-1.src.rock) | 5 |
| http 0.4-0 | All three | [v0.4](https://github.com/daurnimator/lua-http/tree/8841c629cdef9d4c4f1913ddff5b806e49963071) | 25 |
| hurl.nvim 2.3.0-1 | All three | [v2.3.0](https://github.com/jellydn/hurl.nvim/tree/920681a8886df253837eabe9ebc8ad186bcc93b2) | 14 |
| hydra.nvim 1.0.3-1 | All three | [v1.0.3](https://github.com/nvimtools/hydra.nvim/tree/f3d4822060376cb253d4cc0d5af2c272c28de2a7) | 20 |
| i18n 0.9.2-1 | All three | [v0.9.2](https://github.com/kikito/i18n.lua/tree/be5a470da5fe8a8eb979761a4c410a392b360779) | 5 |
| image.nvim master-1 | All three | [6b5e8fa9ba](https://github.com/3rd/image.nvim/tree/6b5e8fa9bad2341a39eb1af19522260182a791f6) | 19 |
| img-clip.nvim 0.6.0-1 | All three | [v0.6.0](https://github.com/hakonharnes/img-clip.nvim/tree/v0.6.0) | 10 |
| immutable 1.0.0-0 | All three | [v1.0.0](https://github.com/evandrolg/immutable/tree/9c020e7e034eaa7ccac813b67349ca3d73bf3f8f) | 1 |
| indent-blankline.nvim 3.10.1-1 | All three | [v3.10.1](https://github.com/lukas-reineke/indent-blankline.nvim/tree/v3.10.1) | 16 |
| inifile 1.1-1 | All three | `inifile.lua` from [v1.1](https://github.com/bartbes/inifile/tree/v1.1) | 1 |
| inky 1.0-1 | All three | [Source rock](https://luarocks.org/inky-1.0-1.src.rock) | 14 |
| inspect 3.1.3-0 | All three | `inspect.lua` from [v3.1.3](https://github.com/kikito/inspect.lua/tree/v3.1.3) | 1 |
| java-tools.nvim 0.2.0-1 | 5.1 | [v0.2.0](https://github.com/Daniel-Brai/java-tools.nvim/tree/6e1931785358f0adf1fac02d74c6d6e3099f5513) | 693 |
| jestronaut 0.6-1 | All three | [v0.6-1](https://github.com/luttje/jestronaut/tree/cf46d14fafd48de91403f9214878cc68a722420e) | 74 |
| jmespath 0.1-0 | All three | [0.1.0](https://github.com/jmespath/jmespath.lua/tree/b27688d0efcbceb64efd08dd2feada6093a3c037) | 1 |
| json.lua 0.1.3-1 | All three | [0.1.3](https://github.com/elfranne/json.lua/tree/b2a08318893a18f11a7ea9f04844ca0b2a716d0a) | 1 |
| jsonpath 1.0-1 | All three | [1.0](https://github.com/hy05190134/lua-jsonpath/tree/2612f7f2debd046c25d4984b62343469af1647d6) | 1 |
| jsonschema 0.9.13-0 | All three | [v0.9.13](https://github.com/api7/jsonschema/tree/ea67dcdb8582554d7f065f709026e9487826475c) | 2 |
| kanban.nvim 1.4.0-1 | All three | [v1.4.0](https://github.com/Kibadda/kanban.nvim/tree/6205d119c5a3c38cd751f0624b6a9b707b3c213e) | 11 |
| kong 3.9.5-0 | All three | [3.9.5](https://github.com/Kong/kong/tree/3.9.5) | 588 |
| kulala.nvim 6.31.1-1 | All three | [v6.31.1](https://github.com/dont-be-evil-company/kulala.nvim/tree/v6.31.1) | 81 |
| lacord 1637789515-0 | 5.3 | [1637789515](https://github.com/Mehgugs/lacord/tree/a40dfb13af78516aceba26d99d3e40565ce0206e) | 16 |
| language 1.0.0-0 | All three | [luarocks-lastest](https://github.com/alejandro-alzate/language-lua/tree/d6f7d11dab17b2dc21c673b99c4bdcd824230c6b) | 1 |
| lapis 1.20.0-1 | All three | [v1.20.0](https://github.com/leafo/lapis/tree/v1.20.0) | 85 |
| laura 1.0.7-0 | All three | [1.0.7-0](https://github.com/dknight/laura/tree/6eb079c129fbc72863927f0152052609d0800773) | 44 |
| lazy.nvim 11.17.5-1 | All three | [v11.17.5](https://github.com/folke/lazy.nvim/tree/v11.17.5) | 54 |
| lazydev.nvim 1.10.0-1 | All three | [v1.10.0](https://github.com/folke/lazydev.nvim/tree/v1.10.0) | 13 |
| lcsv 1.1-1 | 5.3 | [v1.1](https://github.com/daelvn/lcsv/tree/54905340519b1f407ca7ca891868036bf5fdc3f0) | 1 |
| ldoc 1.5.0-1 | All three | [v1.5.0](https://github.com/lunarmodules/ldoc/tree/v1.5.0) | 31 |
| lean.nvim 2026.4.1-1 | All three | [v2026.4.1](https://github.com/Julian/lean.nvim/tree/b7b330a9dd324c0d9d57bb7d9dcbaf871403d3ed) | 85 |
| leetcode.nvim 0.3.1-1 | All three | [v0.3.1](https://github.com/kawre/leetcode.nvim/tree/46c627cc51c36163141b1951e703bfdb437a9e18) | 118 |
| lester 0.1.5-1 | All three | [v0.1.5](https://github.com/edubart/lester/tree/334482cba6d7938c7f98ade951017e0d9ee7ecec) | 1 |
| lift 0.1.0-4 | All three | [v0.1.0](https://github.com/tbastos/lift/tree/9ad646d5f4aa7a4b5041aec7cd8b2157b4f4c0ab) | 19 |
| liquid 0.2.1-1 | All three | [v0.2.1](https://github.com/3scale/liquid-lua/tree/6de1bee109de1ccea198391846dc3dc71e0af714) | 1 |
| ljsonschema 0.1.0-1 | All three | [3scale](https://github.com/3scale/ljsonschema/tree/8e203dec79746322694d3ad8a8ef6e221395218f) | 2 |
| log.lua 0.1.0-1 | All three | [v0.1.0](https://github.com/StephenCathcart/log.lua/tree/173dea293a596297bc88f76843802aad311099d8) | 1 |
| loop 3.0-1 | All three | [Source rock](https://luarocks.org/loop-3.0-1.src.rock) | 11 |
| loopcollections 1.0beta-1 | 5.2, 5.3 | [v1.0beta](https://github.com/renatomaia/loop-collections/tree/5cbf139eaaa87820043cdc285890813e023222b4) | 9 |
| loopdebugging 1.0beta-1 | 5.2, 5.3 | [v1.0beta](https://github.com/renatomaia/loop-debugging/tree/bf89642d03452e4c9bbd721dbd6a0d90b990255e) | 4 |
| loopobjects 1.0beta-1 | 5.2, 5.3 | [v1.0beta](https://github.com/renatomaia/loop-objects/tree/257b3f390540983c19303dde6dc79d08d0e2f6bd) | 4 |
| loopparsing 1.0beta-1 | 5.2, 5.3 | [v1.0beta](https://github.com/renatomaia/loop-parsing/tree/4a71d63875eff35e1f05b2f995d5b9674feeecf9) | 1 |
| loopserializing 1.0beta-1 | 5.2, 5.3 | [v1.0beta](https://github.com/renatomaia/loop-serializing/tree/115bf687eb6db9f68e6c4c0021625f2799728cb8) | 4 |
| lor 0.0.5-4 | All three | [Source rock](https://luarocks.org/lor-0.0.5-4.src.rock) | 53 |
| losc 1.0.1-1 | All three | [v1.0.1](https://github.com/davidgranstrom/losc/tree/6f71db456de303f94fd120096e6f870359ccbdda) | 11 |
| love-i18n 1.0-1 | All three | [v1.0](https://github.com/zhuravkovigor/love-i18n/tree/a2b0b7fa90392abfb71c4c9042f64553bf9c17b0) | 3 |
| love-release 2.0.16-1 | All three | [v2.0.16](https://github.com/MisterDA/love-release/tree/50c3cfdb924e65044af78ac5e2aba8be860a8f2c) | 11 |
| loverocks 0.2.1-1 | 5.1 | [v0.2.1](https://github.com/Alloyed/loverocks/tree/f19834602d4024bb84c16fdd55851c47dd64f690) | 26 |
| lpeg_patterns 0.5-0 | All three | [v0.5](https://github.com/daurnimator/lpeg_patterns/tree/v0.5) | 9 |
| lpeglabel 1.6.2-1 | All three | [v1.6.2-1](https://github.com/sqmedeiros/lpeglabel/tree/912b0b9e8641074408ffc2259e069b188e0c717b) | 1 |
| lpegrex 0.2.2-1 | All three | [v0.2.2](https://github.com/edubart/lpegrex/tree/d6a63930d4dfcd58b5efca387f4cdee495da1723) | 1 |
| lsp_signature.nvim 0.3.1-1 | All three | [v0.3.1](https://github.com/ray-x/lsp_signature.nvim/tree/e92b4e7073345b2a30a56b20db3d541a9aa2771e) | 2 |
| lsp-progress.nvim 2.0.0-1 | All three | [f6d5af1056](https://github.com/linrongbin16/lsp-progress.nvim/tree/f6d5af10563b895ff846346f57cbd4451439f4c1) | 7 |
| ltui 2.8-2 | All three | [v2.8](https://github.com/tboox/ltui/tree/184fb85b37fd086491a7f91698d2e781bd0ca977) | 37 |
| lua_cliargs 3.0.2-1 | All three | [v3.0.2](https://github.com/lunarmodules/lua_cliargs/tree/v3.0.2) | 14 |
| lua-c3class 0.7-2 | 5.2, 5.3 | [v0.7.1](https://github.com/IdVincentYang/lua-classes-c3/tree/c9f42e7932e614fe87cb77f39a44df1b7396ad65) | 1 |
| lua-capnproto 0.1.4-5 | 5.1 | [v0.1.4-5](https://github.com/calio/lua-capnproto/tree/5415c448e188797f46cf1f2cb060733c6d9026c1) | 3 |
| lua-cjson 2.1.0.10-1 | All three | [2.1.0.10](https://github.com/openresty/lua-cjson/tree/2.1.0.10) | 3 |
| lua-codegen 0.3.3-1 | All three | [Source rock](https://luarocks.org/lua-codegen-0.3.3-1.src.rock) | 2 |
| lua-conciseserialization-lua53 0.2.4-1 | 5.3 | [Source rock](https://luarocks.org/lua-conciseserialization-lua53-0.2.4-1.src.rock) | 1 |
| lua-csv 1.1-1 | All three | [Source rock](https://luarocks.org/lua-csv-1.1-1.src.rock) | 1 |
| lua-ddlt 2.8-2 | 5.2, 5.3 | [2/8/2](https://github.com/leiradel/ddlt/tree/9ce8dfc93fd0097e59ae893ca0e7a3a0a525e90b) | 1 |
| lua-emoji 0.1.0-2 | All three | [Source rock](https://luarocks.org/lua-emoji-0.1.0-2.src.rock) | 1 |
| lua-extended 1.1.2-1 | 5.1 | [Source rock](https://luarocks.org/lua-extended-1.1.2-1.src.rock) | 12 |
| lua-language-server 3.15.0-1 | All three | [3.15.0](https://github.com/LuaLS/lua-language-server/tree/32fec3cc99af8b9a1e45c2455a8c3bd0d3e38f66) | 245 |
| lua-leanjson 0.1.1-1 | 5.1 | [v0.1.1](https://github.com/GYWang1983/lua-leanjson/tree/300b8eb46154c67472c57529cfffef0ba0d7ae96) | 22 |
| lua-linq 0.1-0 | 5.3 | [Source rock](https://luarocks.org/lua-linq-0.1-0.src.rock) | 3 |
| lua-messagepack 0.5.4-1 | All three | [Source rock](https://luarocks.org/lua-messagepack-0.5.4-1.src.rock) | 1 |
| lua-messagepack-lua53 0.5.4-1 | 5.3 | [Source rock](https://luarocks.org/lua-messagepack-lua53-0.5.4-1.src.rock) | 1 |
| lua-mqtt 0.3.2-1 | 5.3 | [Source rock](https://luarocks.org/lua-mqtt-0.3.2-1.src.rock) | 2 |
| lua-parser 1.0.4-1 | All three | [v1.0.4](https://github.com/andremm/lua-parser/tree/cd3ca831a360695e490979ef5e5901e14b078ec0) | 4 |
| lua-protobuf 0.6.0-1 | All three | [0.6.0](https://github.com/starwing/lua-protobuf/tree/5158b0a2d4d43d75cc9b1487f6d4f610700e7702) | 1 |
| lua-qjson 0.1.0-1 | 5.1 | [v0.1.0](https://github.com/api7/lua-qjson/tree/910411c9e850d389a0a416c214f088442991369b) | 3 |
| lua-quickcheck 0.2-4 | 5.1, 5.2 | [v0.2-4](https://github.com/Primordus/lua-quickcheck/tree/0789a1e545376faf8f709411d470f3e63408999e) | 34 |
| lua-requests 1.2-2 | All three | [Source rock](https://luarocks.org/lua-requests-1.2-2.src.rock) | 1 |
| lua-resty-aws 1.7.3-1 | All three | [Source rock](https://luarocks.org/lua-resty-aws-1.7.3-1.src.rock) | 269 |
| lua-resty-consul 0.4-0 | All three | [v0.4.0](https://github.com/hamishforbes/lua-resty-consul/tree/c235374df7e84707bb227a60aa6c00dc997bb08e) | 1 |
| lua-resty-cors 0.2-1 | All three | [Source rock](https://luarocks.org/lua-resty-cors-0.2-1.src.rock) | 1 |
| lua-resty-dns-client 6.0.2-1 | All three | [6.0.2](https://github.com/Kong/lua-resty-dns-client/tree/6.0.2) | 7 |
| lua-resty-etcd 1.10.7-0 | All three | [v1.10.7](https://github.com/api7/lua-resty-etcd/tree/5c511fbd3b0fd15de433a11d6483ef0346520ece) | 7 |
| lua-resty-expr 1.3.2-0 | All three | [v1.3.2](https://github.com/api7/lua-resty-expr/tree/e91910500cfda40a7c976b832d59df5efab970c5) | 1 |
| lua-resty-healthcheck 3.1.2-1 | All three | [3.1.2](https://github.com/Kong/lua-resty-healthcheck/tree/3.1.2) | 1 |
| lua-resty-http 0.18.0-0 | All three | [v0.18.0](https://github.com/ledgetech/lua-resty-http/tree/v0.18.0) | 3 |
| lua-resty-ipmatcher 0.6.1-0 | All three | [v0.6.1](https://github.com/api7/lua-resty-ipmatcher/tree/62d4c44d67227e8f3fe02331c2f8b90fe0d7ccd1) | 1 |
| lua-resty-jwt 0.4.0-1 | All three | [Source rock](https://luarocks.org/lua-resty-jwt-0.4.0-1.src.rock) | 7 |
| lua-resty-kafka 0.23-0 | All three | [v0.23](https://github.com/doujiang24/lua-resty-kafka/tree/v0.23) | 15 |
| lua-resty-ljsonschema 1.2.0-2 | All three | [1.2.0](https://github.com/Tieske/lua-resty-ljsonschema/tree/1.2.0) | 4 |
| lua-resty-mlcache 2.8.0-1 | All three | [2.8.0](https://github.com/thibaultcha/lua-resty-mlcache/tree/2.8.0) | 2 |
| lua-resty-mongol 1.0.0-1 | 5.1 | [v1.0.0](https://github.com/Laobei2012/lua-resty-mongol/tree/173b314acd25818a8762b76abc44847fc182cde0) | 17 |
| lua-resty-openssl 1.10.0-1 | All three | [1.10.0](https://github.com/fffonion/lua-resty-openssl/tree/1.10.0) | 81 |
| lua-resty-radixtree 2.9.2-0 | All three | [v2.9.2](https://github.com/api7/lua-resty-radixtree/tree/v2.9.2) | 1 |
| lua-resty-requests 0.7.3-1 | All three | [v0.7.3](https://github.com/tokers/lua-resty-requests/tree/v0.7.3) | 6 |
| lua-resty-session 4.5.0-1 | All three | [v4.5.0](https://github.com/bungle/lua-resty-session/tree/v4.5.0) | 14 |
| lua-resty-template 2.0-1 | All three | [v2.0](https://github.com/bungle/lua-resty-template/tree/v2.0) | 4 |
| lua-string 1.2.1-1 | 5.3 | [1.2.1](https://github.com/stein197/lua-string/tree/bfae2d14616dfea1914b89cfe2451a97351fa7f0) | 1 |
| lua-switch 1.0.0-1 | 5.3 | [1.0.0](https://github.com/stein197/lua-switch/tree/55a6724a8e01c6fe84adeb4c09ed1187b03d237a) | 1 |
| lua-term 0.8-1 | All three | [0.08](https://github.com/hoelzro/lua-term/tree/36ec4e5dd6bf7a485fbab72f0c0940aaa60badfb) | 3 |
| lua-tinyyaml 1.0-0 | All three | [1.0](https://github.com/peposso/lua-tinyyaml/tree/b130c2b375d4560d5b812e1a9c3a60b2a0338d65) | 1 |
| lua-ubjson 0.1.0-1 | All three | [Source rock](https://luarocks.org/lua-ubjson-0.1.0-1.src.rock) | 1 |
| lua-uri 1.0.0-1 | 5.3 | [v1.0.0](https://github.com/Tekenlight/lua-uri/tree/20860714bce5a677d65189d7d1a7739e36ada722) | 38 |
| lua-utils.nvim 1.0.2-1 | All three | [v1.0.2](https://github.com/nvim-neorg/lua-utils.nvim/tree/e565749421f4bbb5d2e85e37c3cef9d56553d8bd) | 1 |
| lua-websockets v2.2-1 | All three | [v2.2](https://github.com/lipp/lua-websockets/tree/f83742cdd4e310ac02fe915337e7b505ba75149f) | 13 |
| luacheck 1.2.0-1 | All three | 55 modules under `src/luacheck/` and `bin/luacheck.lua` from [v1.2.0](https://github.com/lunarmodules/luacheck/tree/v1.2.0) | 56 |
| luacov 0.17.0-1 | All three | [v0.17.0](https://github.com/lunarmodules/luacov/tree/v0.17.0) | 12 |
| luacov-console 1.1.1-1 | All three | [1.1.1](https://github.com/spacewander/luacov-console/tree/1b230467242f98473f7026cf576e362495cdd3a2) | 2 |
| luacov-coveralls 0.2.3-1 | All three | [v0.2.3](https://github.com/moteus/luacov-coveralls/tree/6b1ff746d5b2ceb61b5f1c4f1329139efa470beb) | 6 |
| luacov-html 1.0.0-1 | All three | [v1.0.0](https://github.com/wesen1/luacov-html/tree/36f1941b6d37095572a3aecda3b0d9e1bd7f7ccf) | 22 |
| luacov-reporter-lcov 0.2-0 | All three | [v0.2](https://github.com/daurnimator/luacov-reporter-lcov/tree/188e8fb734646d2600dffe398d9bbad29ecb149a) | 1 |
| luaexpat 1.5.2-1 | All three | [Source rock](https://luarocks.org/luaexpat-1.5.2-1.src.rock) | 3 |
| luaflow 0.1.4-1 | All three | [v0.1.4](https://github.com/calio/luaflow/tree/5dff58ed2c924e809ba8acc5a0f830b0e258fe01) | 1 |
| luafn 0.3-1 | 5.3 | [Source rock](https://luarocks.org/luafn-0.3-1.src.rock) | 1 |
| luafp 1.6-1 | 5.2, 5.3 | [v1.6.1](https://github.com/JesterXL/luafp/tree/d4e25f2ebd856ab62b714fa97ec7bf270d832d2d) | 9 |
| luagraphs 1.0-5 | All three | [v1.0.5](https://github.com/chen0040/lua-graph/tree/08707410f4a1550959e76236fb777c62e498878f) | 20 |
| luajls 0.3-1 | 5.3 | [0.3](https://github.com/javalikescript/luajls/tree/f7176f5444af4f3e84cf85eaa7510e2b72098641) | 105 |
| luajson 1.3.5-1 | All three | [1.3.5](https://github.com/harningt/luajson/tree/1a8f910e9f3c983997609d0c4c66a96cc6a594b1) | 18 |
| luakube 0.1.0alpha-0 | 5.3 | [v0.1.0alpha-0](https://github.com/f4z3r/luakube/tree/25920c8d440e1a8efce19d3ccdb193178503c3f7) | 7 |
| lualogging 1.8.2-1 | All three | [Source rock](https://luarocks.org/lualogging-1.8.2-1.src.rock) | 10 |
| luaossl 20260910-0 | All three | [rel-20260910](https://github.com/wahern/luaossl/tree/e5cd207ccacf2b4201c9d1f3bc2ebb6b4b673e32) | 25 |
| luaposix 37.0-1 | All three | [v37.0](https://github.com/luaposix/luaposix/tree/v37.0) | 8 |
| luarestructure 1.0.0-1 | 5.2, 5.3 | [v1.0.0](https://github.com/deepakjois/luarestructure/tree/0d4a3e8ffcef2c6c9c1166ef3a828eab7bc1931e) | 17 |
| luarocks 3.13.0-1 | All three | [v3.13.0](https://github.com/luarocks/luarocks/tree/v3.13.0) | 101 |
| luarocks-build-treesitter-parser 6.1.1-1 | All three | [v6.1.1](https://github.com/lumen-oss/luarocks-build-treesitter-parser/tree/d68f24c580cdc12b05691908a6ea50bdf04af699) | 1 |
| luarray 1.0.0-1 | 5.3 | [1.0.0](https://github.com/stein197/luarray/tree/349b67698edc9f0ea3b7d898119495d9c43dbcee) | 1 |
| luasec 1.3.2-1 | All three | [Source rock](https://luarocks.org/luasec-1.3.2-1.src.rock) | 2 |
| luasnip 2.5.0-1 | All three | [v2.5.0](https://github.com/L3MON4D3/LuaSnip/tree/v2.5.0) | 82 |
| luasocket 3.1.0-1 | All three | [v3.1.0](https://github.com/lunarmodules/luasocket/tree/95b7efa9da506ef968c1347edf3fc56370f0deed) | 21 |
| luassert 1.9.0-1 | All three | 28 published modules under `src/` from [v1.9.0](https://github.com/lunarmodules/luassert/tree/v1.9.0) | 28 |
| luastream 0.1-3 | 5.1 | [Source rock](https://luarocks.org/luastream-0.1-3.src.rock) | 4 |
| luasystem 0.7.1-1 | All three | [Source rock](https://luarocks.org/luasystem-0.7.1-1.src.rock) | 1 |
| luaterminal 1.16.06.16-4 | 5.2, 5.3 | [1.16.06](https://github.com/aryajur/LuaTerminal/tree/6f0c6ecd3fe66cec6f5a195ffbceb8ee5b8be3f0) | 1 |
| luatest 0.4-1 | All three | [v0.4](https://github.com/mblayman/luatest/tree/v0.4) | 6 |
| luatz 0.4-1 | All three | [v0.4](https://github.com/daurnimator/luatz/tree/v0.4) | 8 |
| LuaUnit 3.4-1 | All three | `luaunit.lua` from [LUAUNIT_V3_4](https://github.com/bluebird75/luaunit/tree/LUAUNIT_V3_4) | 1 |
| lume 2.3.0-0 | All three | [v2.3.0](https://github.com/rxi/lume/tree/b539dc74c7957a12722ef9c4a38554b662f10bcc) | 1 |
| lumen 2.0-0 | All three | [Source rock](https://luarocks.org/lumen-2.0-0.src.rock) | 28 |
| lummander 0.1.0-2 | All three | [v0.1.0-2](https://github.com/Desvelao/lummander/tree/ac3dadf99ec400b9b75b844c7a237919fb0f09e7) | 8 |
| luna 0.2.0-0 | All three | [v0.2.0](https://github.com/fnordpipe/luna/tree/345317a1f13d0870622c2122ac2b6a507b6c30b8) | 1 |
| lunajson 1.2.4-1 | All three | [1.2.4](https://github.com/grafi-tt/lunajson/tree/6af9e1de077d77d5ea492283ca0a180b64a87d01) | 4 |
| lunamark 0.6.0-1 | All three | [0.6.0-1](https://github.com/jgm/lunamark/tree/99597c0770b7e4bcd0939a42b225b444c70f4e5e) | 17 |
| luncheon 0.3.1-1 | All three | [v0.3.1-1](https://github.com/cosock/luncheon/tree/918c1392d8f5b9a2e45fe213f41cc3c4ead49177) | 7 |
| lunit 0.5-2 | 5.1 | [Source rock](https://luarocks.org/lunit-0.5-2.src.rock) | 2 |
| lunitx 0.8-2 | All three | [0.8.2](https://github.com/dcurrie/lunit/tree/67252fddd84c212b7cb0c3a1c6b9fb7391429c54) | 4 |
| lusc 3.0.0-1 | All three | [Source rock](https://luarocks.org/lusc-3.0.0-1.src.rock) | 3 |
| lustache 1.3.1-0 | All three | [v1.3.1-0](https://github.com/Olivine-Labs/lustache/tree/v1.3.1-0) | 4 |
| luxure 0.3.0-3 | All three | [v0.3.0-3](https://github.com/cosock/luxure/tree/e6b1083e5a99066c16b8572414894cf3e90ce046) | 8 |
| magazine.nvim 0.4.5-1 | All three | [0.4.5](https://github.com/iguanacucumber/magazine.nvim/tree/9faa8c4f4ac6beea6cb7921a73c3f60ad0c09974) | 57 |
| markdown 0.34-1 | All three | [Source rock](https://luarocks.org/markdown-0.34-1.src.rock) | 1 |
| markdown-plus.nvim 2.0.1-1 | All three | [36ef546e08](https://github.com/YousefHadder/markdown-plus.nvim/tree/36ef546e086708eacc09f3badbdee517fc3972f7) | 75 |
| markview.nvim 28.3.0-1 | All three | [v28.3.0](https://github.com/OXY2DEV/markview.nvim/tree/3537eb2a9251cad5d7718253768f3772c62233fc) | 80 |
| mason-lspconfig.nvim 2.3.0-1 | All three | [v2.3.0](https://github.com/williamboman/mason-lspconfig.nvim/tree/v2.3.0) | 34 |
| mason.nvim 2.3.1-1 | All three | [v2.3.1](https://github.com/williamboman/mason.nvim/tree/v2.3.1) | 123 |
| mediator2 2.0.0-1 | All three | [Source rock](https://luarocks.org/mediator2-2.0.0-1.src.rock) | 1 |
| mega.cmdparse 1.2.1-1 | All three | [v1.2.1](https://github.com/ColinKennedy/mega.cmdparse/tree/6eafaaec19e8c99717f099df8542a0275be258d6) | 18 |
| mega.logging 1.1.6-1 | All three | [v1.1.6](https://github.com/ColinKennedy/mega.logging/tree/194ad8c300186e73c3eb1ebeb3ede42eb219be3b) | 1 |
| middleclass 4.1.1-0 | All three | `middleclass.lua` from [v4.1.1](https://github.com/kikito/middleclass/tree/v4.1.1) | 1 |
| milua 0.3-0 | All three | [v0.3-0](https://github.com/MiguelMJ/Milua/tree/37e166c6c8e30622551c09011c5d875a24018137) | 4 |
| mini.nvim 0.18.0-1 | All three | [v0.18.0](https://github.com/nvim-mini/mini.nvim/tree/v0.18.0) | 53 |
| mobdebug 0.80-1 | All three | [0.80](https://github.com/pkulchenko/MobDebug/tree/e13cd45b4f176d5a496b3cfbd1efbc3b56e3f270) | 1 |
| morse 0.9.1-1 | 5.2 | [v0.9.1](https://github.com/profburke/morse/tree/5400acde99a7ed0cad7f57a54b2902dbd5389093) | 1 |
| moses 2.1.0-1 | All three | `moses.lua` and `moses_min.lua` from [Moses-2.1.0-1](https://github.com/Yonaba/Moses/tree/Moses-2.1.0-1) | 2 |
| mpd 1.2.0-1 | All three | [v1.2.0](https://github.com/kAworu/lua-mpd/tree/50cb8e2742b63dc0708f2da60d4ea70ca70b50d9) | 1 |
| multicursors.nvim 2.0.0-1 | All three | [v2.0.0](https://github.com/smoka7/multicursors.nvim/tree/782820896b1691ed664e4c24f1cd9793dcb33dfb) | 12 |
| navigator.nvim 0.6-1 | All three | [v0.6](https://github.com/numToStr/Navigator.nvim/tree/52225923679ec866651bb0c2e0691374131ec939) | 4 |
| neo-tree.nvim 3.42.0-1 | All three | [3.42.0](https://github.com/nvim-neo-tree/neo-tree.nvim/tree/3.42.0) | 84 |
| neoconf.nvim 1.4.0-1 | All three | [v1.4.0](https://github.com/folke/neoconf.nvim/tree/054c602dcf143337151ecaa7fd4465ecfa7d27f0) | 19 |
| neodev.nvim 3.0.0-1 | All three | [v3.0.0](https://github.com/folke/neodev.nvim/tree/1f4ebcc10852518166ce165e57d425a4265a10d4) | 13 |
| neogit 3.0.0-1 | All three | [v3.0.0](https://github.com/NeogitOrg/neogit/tree/v3.0.0) | 136 |
| neoscroll.nvim 0.2.0-1 | All three | [0.2.0](https://github.com/karb94/neoscroll.nvim/tree/a731f66f1d39ec6175fd201c5bf849e54abda99c) | 13 |
| neotest 5.20.0-1 | All three | [1c529a1ef9c82e8131e872368415cecc2bb86ea2](https://github.com/nvim-neotest/neotest/tree/1c529a1ef9c82e8131e872368415cecc2bb86ea2) | 54 |
| nibiru 0.1-1 | All three | [Source rock](https://luarocks.org/nibiru-0.1-1.src.rock) | 16 |
| nightfox.nvim 3.10.0-1 | All three | [v3.10.0](https://github.com/EdenEast/nightfox.nvim/tree/v3.10.0) | 97 |
| no-neck-pain.nvim 3.0.0-1 | All three | [v3.0.0](https://github.com/shortcuts/no-neck-pain.nvim/tree/f3a017db332468196ac040c01b698a8baebbb355) | 12 |
| noice.nvim 4.10.0-1 | All three | [v4.10.0](https://github.com/folke/noice.nvim/tree/v4.10.0) | 65 |
| notes.nvim 0.1.0-1 | All three | [v0.1.0](https://github.com/1321tremblay/notes.nvim/tree/64f440f023e7f224b8a73b1d9b79d679cec94005) | 2 |
| nui.nvim 0.4.0-1 | All three | [0.4.0](https://github.com/MunifTanjim/nui.nvim/tree/0.4.0) | 20 |
| nuid 1.0.1-1 | All three | [v1.0.1](https://github.com/SamOrlando/lua-nuid/tree/97c2b94a6d56455be251dcab8c5fb4310f7f9026) | 2 |
| nvim-autopairs 0.10.0-1 | All three | [0.10.0](https://github.com/windwp/nvim-autopairs/tree/0.10.0) | 17 |
| nvim-bqf 1.1.1-1 | All three | [v1.1.1](https://github.com/kevinhwang91/nvim-bqf/tree/654c904d5ad9dc4846445056086168e25bd8ba2d) | 29 |
| nvim-cmp 0.0.2-1 | All three | [v0.0.2](https://github.com/hrsh7th/nvim-cmp/tree/v0.0.2) | 57 |
| nvim-cokeline 0.4.0-1 | All three | [v0.4.0](https://github.com/willothy/nvim-cokeline/tree/8b877a972337623f3f28f85a71611b2a08911b3a) | 17 |
| nvim-dap-ui 4.0.0-1 | All three | [v4.0.0](https://github.com/rcarriga/nvim-dap-ui/tree/v4.0.0) | 33 |
| nvim-dev-container 0.2.0-1 | All three | [0.2.0](https://github.com/esensar/nvim-dev-container/tree/de5ca3b31b8305969f5740d10badd0a6c167d0d7) | 13 |
| nvim-java 1.0.0-1 | All three | [v1.0.0](https://github.com/nvim-java/nvim-java/tree/02e3d5cf338d41d33cbba42a968da280c3ced437) | 19 |
| nvim-java-core 1.0.0-1 | All three | [v1.0.0](https://github.com/nvim-java/nvim-java-core/tree/072e145a90e341ffd1d01d29601eb5c85f5dcc30) | 22 |
| nvim-java-dap 1.0.0-1 | All three | [v1.0.0](https://github.com/nvim-java/nvim-java-dap/tree/55c90c5d2414f6e66f843f38e111bee284d71e61) | 3 |
| nvim-lightbulb 1.0.0-1 | All three | [v1.0.0](https://github.com/kosayoda/nvim-lightbulb/tree/v1.0.0) | 2 |
| nvim-lspconfig 2.12.0-1 | All three | [v2.12.0](https://github.com/neovim/nvim-lspconfig/tree/v2.12.0) | 858 |
| nvim-metals 0.9.x-1 | All three | [v0.9.x](https://github.com/scalameta/nvim-metals/tree/c6268555d0b471262af78818f11a086ddf30688b) | 20 |
| nvim-nio 1.10.1-1 | All three | [21f5324bfac14e22ba26553caf69ec76ae8a7662](https://github.com/nvim-neotest/nvim-nio/tree/21f5324bfac14e22ba26553caf69ec76ae8a7662) | 14 |
| nvim-notify 3.15.0-1 | All three | [v3.15.0](https://github.com/rcarriga/nvim-notify/tree/v3.15.0) | 32 |
| nvim-possession 0.3.2-1 | All three | [v0.3.2](https://github.com/gennaro-tedesco/nvim-possession/tree/559940aa77f7b78e6c2df49f4bb5233bb60f5df3) | 8 |
| nvim-scrollview 6.3.0-1 | All three | [v6.3.0](https://github.com/dstein64/nvim-scrollview/tree/ff8c8b76170f0062aa00f2609b48235e9cc3d131) | 19 |
| nvim-snippets 1.0.0-1 | All three | [v1.0.0](https://github.com/garymjr/nvim-snippets/tree/5fae279c75d8b6bd608574a180b46a605b0a73c3) | 4 |
| nvim-snippy 2.0.0-1 | All three | [v2.0.0](https://github.com/dcampos/nvim-snippy/tree/7e500286eb880032391107f6d0ee28211ba3eb3c) | 18 |
| nvim-surround 4.0.5-1 | All three | [v4.0.5](https://github.com/kylechui/nvim-surround/tree/v4.0.5) | 13 |
| nvim-treesitter-context 1.0.0-1 | All three | [v1.0.0](https://github.com/nvim-treesitter/nvim-treesitter-context/tree/v1.0.0) | 8 |
| nvim-ufo 1.5.0-1 | All three | [v1.5.0](https://github.com/kevinhwang91/nvim-ufo/tree/v1.5.0) | 39 |
| nvim-web-devicons 0.100-1 | All three | [v0.100](https://github.com/nvim-tree/nvim-web-devicons/tree/v0.100) | 4 |
| nvim-window-picker 2.4.0-1 | All three | [v2.4.0](https://github.com/s1n7ax/nvim-window-picker/tree/v2.4.0) | 13 |
| nwunsch 1.0-1 | All three | [v1.0.0](https://github.com/0xnu/nwunsch_lua/tree/f1f3d576a07497e9ae36f32380f4e10844f60ad0) | 1 |
| objectlua 0.4.10-1 | All three | [Source rock](https://luarocks.org/objectlua-0.4.10-1.src.rock) | 4 |
| obsidian.nvim 3.16.7-1 | All three | [v3.16.7](https://github.com/obsidian-nvim/obsidian.nvim/tree/v3.16.7) | 149 |
| oil.nvim 2.16.0-1 | All three | [v2.16.0](https://github.com/stevearc/oil.nvim/tree/v2.16.0) | 40 |
| onedark.nvim 1.0.3-1 | All three | [v1.0.3](https://github.com/navarasu/onedark.nvim/tree/v1.0.3) | 9 |
| onedarkpro.nvim 2.29.0-1 | All three | [v2.29.0](https://github.com/olimorris/onedarkpro.nvim/tree/24c806cb85c1f84d9faaff457cf7aa87c685a070) | 128 |
| onenord.nvim 0.7.0-1 | All three | [v0.7.0](https://github.com/rmehri01/onenord.nvim/tree/749ee2f7fdeb9a02f25195d4850d2ff16240c863) | 9 |
| org.nvim 3.12.1-1 | All three | [v3.12.1](https://github.com/xheisenbugx/org.nvim/tree/47123230ea64fdba2941a86bd42bad7a68f15be8) | 680 |
| orgmode 0.7.5-1 | All three | [0.7.5](https://github.com/nvim-orgmode/orgmode/tree/0.7.5) | 131 |
| otter.nvim 2.14.7-1 | All three | [v2.14.7](https://github.com/jmbuhr/otter.nvim/tree/0b38ccef44a805e8b378f5f6ce38aad0642c9366) | 9 |
| overseer.nvim 2.1.0-1 | All three | [v2.1.0](https://github.com/stevearc/overseer.nvim/tree/v2.1.0) | 91 |
| path 1.1.0-1 | All three | [v1.1.0](https://github.com/mah0x211/lua-path/tree/35f8e6b0e8f9a735ecc5b4834147fad83e42851d) | 1 |
| patterns.nvim 2.1.1-1 | All three | [v2.1.1](https://github.com/OXY2DEV/patterns.nvim/tree/f45abad8b6e8606279c933017d68dcf1d0dc53d4) | 15 |
| pegasus 1.1.0-0 | All three | [Source rock](https://luarocks.org/pegasus-1.1.0-0.src.rock) | 11 |
| pegex 0.2-1 | All three | [v0.2](https://github.com/jugglerchris/ta-regex/tree/f98044df210e5cd010c8260f2a81c882e2c60b75) | 1 |
| penlight 1.14.0-3 | All three | 39 published modules under `lua/pl/` from [1.14.0](https://github.com/lunarmodules/Penlight/tree/1.14.0) | 39 |
| persistence.nvim 3.1.0-1 | All three | [v3.1.0](https://github.com/folke/persistence.nvim/tree/v3.1.0) | 2 |
| pgmoon 1.18.0-1 | All three | [v1.18.0](https://github.com/leafo/pgmoon/tree/v1.18.0) | 10 |
| plenary.nvim 0.1.4-1 | All three | [v0.1.4](https://github.com/nvim-lua/plenary.nvim/tree/v0.1.4) | 80 |
| postgres 0.7.1-1 | All three | [v0.7.1](https://github.com/mah0x211/lua-postgres/tree/461f58d3cac51243438d22fdc8e7cc4289fb78bb) | 41 |
| pprint 0.2.0-0 | 5.2, 5.3 | [v0.2.0](https://github.com/zlj-zz/pprint/tree/a71a4bfab75e22dcefc08b74c3e071e853acb336) | 1 |
| promise 0.1-0 | All three | [v0.1](https://github.com/Olivine-Labs/promise/tree/881a3a5ed1e050a1c5fdaee39f05ee2af694b3db) | 1 |
| protobuf 1.1.2-0 | 5.1, 5.2 | [v1.1.2](https://github.com/djungelorm/protobuf-lua/tree/6283ce3a3b9f707e42b48d269ad1a046c1711c4b) | 9 |
| quicker.nvim 1.5.1-1 | All three | [v1.5.1](https://github.com/stevearc/quicker.nvim/tree/4a6883cb13fe097a20a046eb55f6dffd239276e3) | 13 |
| rainbow-delimiters.nvim 0.12.0-1 | All three | [v0.12.0](https://github.com/HiPhish/rainbow-delimiters.nvim/tree/b81d594e82b6ca1530797bdcfd16a1219250a2d8) | 22 |
| reactivex 0.1.0-1 | All three | [v0.1.0](https://github.com/4O4/lua-reactivex/tree/d2b8244cc8bd6ade712f05f36204765037fa4ec5) | 69 |
| redis 0.1.0-1 | All three | [v0.1.0](https://github.com/mah0x211/lua-redis/tree/fe00eb633804cea058de426ab57771b018cd7c37) | 4 |
| refer.nvim 0.7.1-1 | All three | [v0.7.1](https://github.com/juniorsundar/refer.nvim/tree/18bcca39ffe69fe280a00f33f794bdd977252ae7) | 24 |
| render-markdown.nvim 8.15.0-1 | All three | [d0eec75532054052517b493f70d9e804fb40a35c](https://github.com/MeanderingProgrammer/render-markdown.nvim/tree/d0eec75532054052517b493f70d9e804fb40a35c) | 78 |
| restserver 0.6-1 | All three | [v0.6](https://github.com/hishamhm/restserver/tree/e975dce8f23be4b8152158e0fbed07ec49a2c5d1) | 2 |
| rose-pine 3.0.2-1 | All three | [v3.0.2](https://github.com/rose-pine/neovim/tree/v3.0.2) | 15 |
| rxlua 0.0.3-1 | All three | [v0.0.3](https://github.com/bjornbytes/RxLua/tree/f128b4844afd02740f423b66aa92b72c4efd8219) | 1 |
| sailor 0.5-4 | 5.1, 5.2 | [v0.5-alpha](https://github.com/sailorproject/sailor/tree/f0c46d85273c63f3b0c0682599d0ff89f67a6e7b) | 41 |
| say 1.4.1-3 | All three | `src/say/init.lua` from [v1.4.1](https://github.com/lunarmodules/say/tree/v1.4.1) | 1 |
| scheduler 1.1-1 | 5.2, 5.3 | [v1.1-1](https://github.com/ryanplusplus/scheduler.lua/tree/708959df3daff7ad75258aff078e658ec6a7ddb3) | 1 |
| screenkey.nvim 2.4.2-1 | All three | [v2.4.2](https://github.com/NStefan002/screenkey.nvim/tree/16390931d847b1d5d77098daccac4e55654ac9e2) | 7 |
| scrollbar.nvim 0.4.0-1 | All three | [v0.4.0](https://github.com/Xuyuanp/scrollbar.nvim/tree/72a4174a47a89b7f89401fc66de0df95580fa48c) | 1 |
| serpent 0.30-2 | All three | `src/serpent.lua` from [0.30](https://github.com/pkulchenko/serpent/tree/0.30) | 1 |
| shiplog 0.0.1-1 | 5.3 | [Source rock](https://luarocks.org/shiplog-0.0.1-1.src.rock) | 4 |
| smart-splits.nvim 2.1.0-1 | All three | [v2.1.0](https://github.com/mrjones2014/smart-splits.nvim/tree/ba2850ff3d3b09785a7105c69d06a12117d4b97d) | 22 |
| snacks.nvim 2.31.0-1 | All three | [v2.31.0](https://github.com/folke/snacks.nvim/tree/v2.31.0) | 127 |
| sqlite.lua 1.2.2-1 | All three | [v1.2.2](https://github.com/kkharji/sqlite.lua/tree/6c00ab414dc1b69621b145908c582b747f24b46e) | 15 |
| structlog.nvim 0.1-1 | All three | [v0.1](https://github.com/Tastyep/structlog.nvim/tree/f84ca0513f75f41b074c31ecc217dd1991f5d45e) | 15 |
| stuart 2.0.5-0 | All three | [Source rock](https://luarocks.org/stuart-2.0.5-0.src.rock) | 27 |
| symdiff 1.0-3 | All three | [v1.0.3](https://github.com/wqferr/symdiff/tree/da41f274abcec1b0e39d06615f72c3397d622f94) | 2 |
| tabby.nvim 2.8.1-1 | All three | [v2.8.1](https://github.com/nanozuki/tabby.nvim/tree/3c130e1fcb598ce39a9c292847e32d7c3987cf11) | 29 |
| taskwarrior.nvim 1.6.0-1 | All three | [v1.6.0](https://github.com/MattHandzel/taskwarrior.nvim/tree/8dce054ed836b540e399ddfa41cd4b39f45e9ca6) | 69 |
| tcheck 0.1-1 | 5.3 | [Source rock](https://luarocks.org/tcheck-0.1-1.src.rock) | 1 |
| teal-language-server 0.3.0-1 | All three | [0.3.0](https://github.com/teal-language/teal-language-server/tree/87f2a958bafc6e8dc1e492977221e283e8b36a54) | 24 |
| tealdoc 0.3.0-1 | All three | [v0.3.0](https://github.com/teal-language/tealdoc/tree/082ac1746200b424d1b960f445726ebce02be8b9) | 17 |
| telescope-frecency.nvim 1.2.2-1 | All three | [1.2.2](https://github.com/nvim-telescope/telescope-frecency.nvim/tree/d4f1bb2a939cc02720bceb635095246751db144f) | 40 |
| telescope.nvim 0.2.2-1 | All three | [v0.2.2](https://github.com/nvim-telescope/telescope.nvim/tree/v0.2.2) | 74 |
| template-text 0.2.2-1 | 5.2, 5.3 | [v0.2.2](https://github.com/mfrigerio17/lua-template-engine/tree/09f3734b1e250c1b0c8070289255a092a3b7e1e8) | 1 |
| terminal 0.1.0-1 | All three | [Source rock](https://luarocks.org/terminal-0.1.0-1.src.rock) | 36 |
| tersen 0.1.0-1 | 5.3 | [v0.1.0](https://github.com/sobjornstad/tersen/tree/8facf7b60bb864e29ff955b8c5f77a52a50eb215) | 11 |
| testcase 0.19.0-1 | All three | [v0.19.0](https://github.com/mah0x211/lua-testcase/tree/d62f92403e8b66cd34c4876366baebcb391b4b6e) | 12 |
| timerwheel 1.0.2-2 | All three | [Source rock](https://luarocks.org/timerwheel-1.0.2-2.src.rock) | 1 |
| tinytoml 1.0.1-1 | All three | [1.0.1](https://github.com/FourierTransformer/tinytoml/tree/a23de19889b0e21bbbf661b9270b1146e99d6fac) | 1 |
| tl 0.24.8-1 | All three | [v0.24.8](https://github.com/teal-language/tl/tree/2b6b3c2e53249f3b910e07fc9e7cc03f6b14f3ea) | 1 |
| todo-comments.nvim 1.5.0-1 | All three | [v1.5.0](https://github.com/folke/todo-comments.nvim/tree/v1.5.0) | 11 |
| tokyonight.nvim 4.14.1-1 | All three | [v4.14.1](https://github.com/folke/tokyonight.nvim/tree/v4.14.1) | 143 |
| trouble.nvim 3.7.1-1 | All three | [v3.7.1](https://github.com/folke/trouble.nvim/tree/v3.7.1) | 35 |
| tulip 0.2.4-1 | 5.3 | [Source rock](https://luarocks.org/tulip-0.2.4-1.src.rock) | 49 |
| twilight.nvim 1.0.0-1 | All three | [v1.0.0](https://github.com/folke/twilight.nvim/tree/8bb7fa7b918baab1ca81b977102ddb54afa63512) | 4 |
| vusted 2.5.3-1 | All three | [v2.5.3](https://github.com/notomo/vusted/tree/v2.5.3) | 4 |
| which-key.nvim 3.17.0-1 | All three | [v3.17.0](https://github.com/folke/which-key.nvim/tree/v3.17.0) | 27 |
| windline.nvim 1.1.0-1 | All three | [1.1.0](https://github.com/windwp/windline.nvim/tree/55b7d08c12a637e56392c3e780acc680e8866211) | 33 |
| wjson 0.9-4 | 5.2, 5.3 | [v0.9-4](https://github.com/winterstream/wjson/tree/1adfa6dbcf43f80b42e08687d1fdc0d06ff50152) | 1 |
| xml2lua 1.6-2 | All three | `xml2lua.lua`, `XmlParser.lua`, and three `xmlhandler/` modules from [v1.6-2](https://github.com/manoelcampos/xml2lua/tree/v1.6-2) | 5 |
| yazi.nvim master-1 | All three | [8437add6ae](https://github.com/mikavilpas/yazi.nvim/tree/8437add6ae7f83d39627d1f85ab765768a4cc991) | 15 |
| zen-mode.nvim 1.4.1-1 | All three | [v1.4.1](https://github.com/folke/zen-mode.nvim/tree/v1.4.1) | 5 |

## Adding a release

1. Check the rockspec against the published source rock or tagged archive, including bundled and
   generated modules. Skip a release if its sources are incomplete. Keep the shipped Lua files
   and notices together and record the version, LuaRocks listings, upstream source and file count.
2. Run `bun tests/corpus/compatibility.ts --write` and review [compatibility.json](compatibility.json).
   Unlisted sources must compile everywhere. Each subset lists the releases that accept its sources.
   An empty set preserves sources that none can compile. Run the command without `--write` to verify
   the results. Regular runs check expected rejections with `luac -p` and compile accepted sources in both modes.
3. Run the LuaRocks corpus with and without `--solve` and inspect the JSON reports before updating
   the baselines. Each entry limits differing prototypes and counts for both builds of a source.
   Record tighter limits after `--solve` in the optional `solved` field. A source without an entry
   must match on the first attempt in a default run.
