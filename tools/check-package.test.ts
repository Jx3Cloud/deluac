import { expect, test } from "bun:test";
import { checkPackagePaths } from "./check-package";

const sources = ["src/lib.rs", "src/main.rs", "src/source/render.rs"];
const entries = [
  "Cargo.lock", "Cargo.toml", "Cargo.toml.orig", "LICENSE", "README.md", "PASSES.md",
  ...sources, "src/source_runtime.lua", "src/source/closing.lua", "src/source/numeric_for.lua",
].map(path => `deluac-1.2.3/${path}`);

test("allow the runtime and optional Cargo metadata", () => {
  checkPackagePaths(entries, "1.2.3", sources);
  checkPackagePaths([...entries, "deluac-1.2.3/.cargo_vcs_info.json"], "1.2.3", sources);
});

test("reject corpus data, arbitrary scripts and unrelated files even if tracked", () => {
  for (const path of [
    "tests/corpus/example.lua", "src/corpus/example.rs", "src/source/input.luac",
    "src/example.lua", "src/../example.rs", "tools/check-package.ts", "target/report.json",
  ]) {
    expect(() => checkPackagePaths([...entries, `deluac-1.2.3/${path}`], "1.2.3", [...sources, path]))
      .toThrow("Unexpected file");
  }
});

test("reject an untracked Rust file, missing files and an incorrect version", () => {
  expect(() => checkPackagePaths([...entries, "deluac-1.2.3/src/extra.rs"], "1.2.3", sources))
    .toThrow("Unexpected file");
  expect(() => checkPackagePaths(entries.slice(1), "1.2.3", sources)).toThrow("Missing release files");
  expect(() => checkPackagePaths(entries, "1.2.3", [...sources, "src/new.rs"])).toThrow("src/new.rs");
  expect(() => checkPackagePaths(entries, "1.2.4", sources)).toThrow("version");
});
