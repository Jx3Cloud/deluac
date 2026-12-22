# deluac on GitHub Pages

This static site runs the [TypeScript bindings](../bindings/typescript) and a Lua compiler in a web worker. It has no backend, analytics or third-party requests at runtime. Files and edits stay in memory. Only public example IDs and Lua versions appear in links.

## Preview locally

Install Rust, Bun 1.4.4 and `tar`. From the repository root, run the following commands.

```sh
rustup target add wasm32-unknown-unknown
(cd bindings/typescript && bun install --frozen-lockfile --ignore-scripts)
cd site
bun install --frozen-lockfile --ignore-scripts
bun run build
bun run preview
```

Open [the local preview](http://127.0.0.1:4173/deluac/). The server exposes `dist/` under the same project path as GitHub Pages. Set `PORT` to use another port. Rebuild and refresh after editing.

The first build downloads [WASI SDK 35](https://github.com/WebAssembly/wasi-sdk/releases/tag/wasi-sdk-35) on x86-64 and ARM64 Linux and macOS, plus five [Lua source archives](https://www.lua.org/ftp/). It verifies their SHA-256 checksums and caches them in `target/site-build/`. Set `WASI_SDK_PATH` to an existing SDK installation to skip its download. The compiler build uses the SDK's `bin/clang` and [WebAssembly exception support](https://github.com/WebAssembly/wasi-sdk/blob/main/SetjmpLongjmp.md).

## Use the playground

- Pick an example, then choose **Edit Lua**. Change the program and click **Compile** or press **Ctrl+Enter** or **⌘+Enter**. **Strip debug info** drops optional names and line information. Changing versions recompiles the input.
- Open or drop a UTF-8 `.lua` file or a compiled chunk. **Paste bytes** accepts hexadecimal pairs or Base64. The bytecode header determines the dialect for binary inputs. Editing a binary starts from its recovered source.
- Compare **Hex** and **Assembly** with the recovered Lua. The input download saves the bytecode, the complete instruction listing or the edited source according to the active view. The output download saves UTF-8 Lua.
- **Readable** uses `-O3`. **Roundtrip** uses `-O0` to favor bytecode matches. Use the [native CLI](../README.md#round-trip-samples) to verify a match or run `--solve`.
- The **Stripped names** example supplies a declaration for `pointer.position`. In **Options**, edit or remove the declaration to see its effect on the recovered names.
- The WebAssembly compilers target Lua 5.1.5, 5.2.4, 5.3.6, 5.4.9 and 5.5.1. Downloaded chunks use the compiler's WebAssembly layout. A native Lua VM can require a different layout.

Compilation loads text and dumps bytecode without calling the Lua function. The bytecode reader never passes a binary input to a Lua VM. Inputs are limited to 512 KiB of source or 4 MiB of bytecode. The page bounds the highlighted preview of large results. Copy and download use the full result.

## Check a build

Run the following commands from `site/` after `bun run build`.

```sh
bun run test
bun run test:browser
```

The first command exercises the built compiler modules and Rust SDK. The second uses an installed Chromium or Google Chrome, starts its own loopback server and checks the interactive page. Set `CHROME` to the browser executable if it is outside `PATH`.

Keep new examples in [examples/index.ts](examples/index.ts). The browser compiles these snippets on demand. The build only writes the selected site assets, WebAssembly modules and notices to `site/dist/`.

## GitHub Pages

Select **GitHub Actions** as the [Pages publishing source](https://docs.github.com/en/pages/getting-started-with-github-pages/using-custom-workflows-with-github-pages). Run [Publish GitHub Pages](../.github/workflows/pages.yml) manually on `main`. The build job checks the site and uploads only `site/dist/`. The deployment job uses the `github-pages` environment. A commit alone does not deploy the site.
