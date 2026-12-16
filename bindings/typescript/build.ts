import { homedir } from "node:os";
import { resolve } from "node:path";

// Keep local paths out of the panic locations embedded in the package.
const remap = [homedir(), resolve(import.meta.dir, "../..")]
  .map(path => `--remap-path-prefix=${path}=.`);

// Ask Cargo for the artifact path so CARGO_TARGET_DIR and local config work.
const build = Bun.spawnSync([
  "cargo", "rustc", "--locked", "-p", "deluac", "--lib", "--target", "wasm32-unknown-unknown",
  "--profile", "wasm", "--features", "wasm-api", "--crate-type", "cdylib",
  "--config", `target.wasm32-unknown-unknown.rustflags=${JSON.stringify(remap)}`,
  "--message-format", "json-render-diagnostics",
], { cwd: import.meta.dir, stderr: "inherit" });
if (!build.success) process.exit(build.exitCode || 1);

const artifact = build.stdout.toString().trim().split("\n")
  .map(line => JSON.parse(line))
  .find(event => event.reason === "compiler-artifact" && event.target.name === "deluac");
const file = artifact?.filenames.find((name: string) => name.endsWith(".wasm"));
if (!file) throw new Error("Cargo did not produce deluac.wasm");
await Bun.write(new URL("./dist/deluac.wasm", import.meta.url), Bun.file(file));
