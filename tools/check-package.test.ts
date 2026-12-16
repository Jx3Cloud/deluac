import { expect, test } from "bun:test";
import { checkPackageLock, checkPackagePaths } from "./check-package";

const sources = ["src/lib.rs", "src/source/render.rs"];
const common = ["Cargo.lock", "Cargo.toml", "Cargo.toml.orig", "LICENSE", "README.md"];
const runtime = ["src/source_runtime.lua", "src/source/closing.lua", "src/source/numeric_for.lua"];
const name = "deluac-decompiler";
const entries = [...common, ...sources, ...runtime].map(path => `${name}-1.2.3/${path}`);

test("archive lockfiles pin both sibling packages and external dependencies", () => {
  const member = { name, version: "1.2.3" } as const;
  const source = "registry+https://github.com/rust-lang/crates.io-index";
  const core = { name: "deluac-core", version: "1.2.3", source, checksum: "core-hash" };
  const other = { name: "anyhow", version: "1.0.0", source, checksum: "external-hash" };
  const hashes = new Map([["deluac-core-1.2.3", core.checksum], ["anyhow-1.0.0", other.checksum]]);
  checkPackageLock([member, core, other], member, hashes);
  for (const dep of [core, other]) {
    for (const checksum of [undefined, "different"]) {
      expect(() => checkPackageLock([member, { ...dep, checksum }], member, hashes)).toThrow(dep.name);
    }
  }
  expect(() => checkPackageLock([core, other], member, hashes)).toThrow("local package");
  expect(() => checkPackageLock([member, { ...core, source: undefined }], member, hashes)).toThrow("local package");
});

test("only the decompiler ships the Lua runtime", () => {
  checkPackagePaths(entries, name, "1.2.3", sources);
  checkPackagePaths([...entries, `${name}-1.2.3/.cargo_vcs_info.json`], name, "1.2.3", sources);
  for (const library of ["deluac", "deluac-core", "deluac-vm"] as const) {
    const files = [...common, ...sources].map(path => `${library}-1.2.3/${path}`);
    checkPackagePaths(files, library, "1.2.3", sources);
    expect(() => checkPackagePaths([...files, `${library}-1.2.3/${runtime[0]}`], library, "1.2.3", sources))
      .toThrow("Unexpected file");
  }
  const cli = [...common, "src/main.rs", "PASSES.md"].map(path => `deluac-cli-1.2.3/${path}`);
  checkPackagePaths(cli, "deluac-cli", "1.2.3", ["src/main.rs"]);
});

test("reject corpus data, arbitrary scripts and unrelated files even if tracked", () => {
  for (const path of [
    "tests/corpus/example.lua", "src/corpus/example.rs", "src/source/input.luac",
    "src/example.lua", "src/../example.rs", "tools/check-package.ts", "target/report.json",
  ]) {
    expect(() => checkPackagePaths([...entries, `${name}-1.2.3/${path}`], name, "1.2.3", [...sources, path]))
      .toThrow("Unexpected file");
  }
});

test("reject an untracked Rust file, missing files and an incorrect version", () => {
  expect(() => checkPackagePaths([...entries, `${name}-1.2.3/src/extra.rs`], name, "1.2.3", sources))
    .toThrow("Unexpected file");
  expect(() => checkPackagePaths(entries.slice(1), name, "1.2.3", sources)).toThrow("Missing release files");
  expect(() => checkPackagePaths(entries, name, "1.2.3", [...sources, "src/new.rs"])).toThrow("src/new.rs");
  expect(() => checkPackagePaths(entries, name, "1.2.4", sources)).toThrow("version");
  expect(() => checkPackagePaths(entries, "deluac-vm", "1.2.3", sources)).toThrow("crate name");
});
