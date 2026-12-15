import { readFileSync } from "node:fs";
import { join } from "node:path";

// Only these Lua files are part of the decompiler itself.
const required = [
  "Cargo.toml", "Cargo.toml.orig", "Cargo.lock", "LICENSE", "README.md", "PASSES.md",
  "src/lib.rs", "src/main.rs",
  "src/source_runtime.lua", "src/source/closing.lua", "src/source/numeric_for.lua",
];

export function checkPackagePaths(entries: Iterable<string>, version: string, sources: string[]) {
  const prefix = `deluac-${version}/`;
  const expected = new Set(required);
  for (const path of sources) {
    if (/^src\/(?:\w+\/)*\w+\.rs$/.test(path) && !path.split("/").includes("corpus")) {
      expected.add(path);
    }
  }

  for (const entry of entries) {
    if (!entry.startsWith(prefix)) throw new Error("Unexpected crate name or version");
    const path = entry.slice(prefix.length);
    // Cargo generates this only when it recognizes the repository format.
    if (path === ".cargo_vcs_info.json") continue;
    if (!expected.delete(path)) throw new Error("Unexpected file in the crate");
  }
  if (expected.size) throw new Error(`Missing release files: ${[...expected].join(", ")}`);
}

if (import.meta.main) {
  const { version } = Bun.TOML.parse(readFileSync("Cargo.toml", "utf8")).package;
  const root = `deluac-${version}`;
  const bytes = readFileSync(join(process.env.CARGO_TARGET_DIR ?? "target", "package", `${root}.crate`));
  const files = await new Bun.Archive(bytes).files();
  const tracked = Bun.spawnSync(["git", "ls-files", "-z", "--", "src"]);
  if (!tracked.success) throw new Error("Could not list tracked sources");
  checkPackagePaths(files.keys(), version, tracked.stdout.toString().split("\0"));

  for (const [entry, file] of files) {
    const path = entry.slice(root.length + 1);
    if (path === "Cargo.toml" || path === ".cargo_vcs_info.json") continue;
    const original = path === "Cargo.toml.orig" ? "Cargo.toml" : path;
    if (!readFileSync(original).equals(await file.bytes())) {
      throw new Error(`Packaged file differs from checkout: ${original}`);
    }
  }
  console.log(new Bun.CryptoHasher("sha256").update(bytes).digest("hex"));
}
