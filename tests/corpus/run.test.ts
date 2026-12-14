import { expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { readRoundtripRows, summarizeSources } from "../../tools/roundtrip-report";
import { scanSources, sourceVersions } from "./compatibility";
import { selectCompilers, versions } from "./compilers";

test("keep both package paths but measure byte-identical Lua sources once", () => {
  const root = mkdtempSync(join(tmpdir(), "deluac-corpus-"));
  try {
    writeFileSync(join(root, "b.lua"), "return 1");
    writeFileSync(join(root, "a.lua"), "return 1");
    writeFileSync(join(root, "c.lua"), "return 2");
    writeFileSync(join(root, "LICENSE"), "notice");
    expect(scanSources(root)).toEqual({ files: 3, sources: ["a.lua", "c.lua"] });
    writeFileSync(join(root, "chunk.lua"), "\x1bLua");
    expect(() => scanSources(root)).toThrow("Binary chunk");
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("compatibility is a set of releases, including gaps and unsupported sources", () => {
  const scan = { files: 4, sources: ["shared.lua", "escape.lua", "other.lua"] };
  const manifest = {
    files: 4,
    sources: 3,
    subsets: [
      { versions: ["5.1.2", "5.1.5", "5.3.6"], samples: ["escape.lua"] },
      { versions: [], samples: ["other.lua"] },
    ],
  };
  const matrix = sourceVersions(scan, manifest);
  expect(matrix.get("shared.lua")).toEqual(versions);
  expect(matrix.get("escape.lua")).toEqual(["5.1.2", "5.1.5", "5.3.6"]);
  expect(matrix.get("other.lua")).toEqual([]);
  expect(() => sourceVersions({ ...scan, files: 3 }, manifest)).toThrow("compatibility.json");
  expect(() => sourceVersions({ ...scan, sources: scan.sources.slice(1) }, manifest)).toThrow("compatibility.json");
  for (const group of [
    { versions: ["5.1.2"], samples: ["missing.lua"] },
    { versions: ["5.1.5"], samples: ["escape.lua"] },
    { versions: ["5.2.4", "5.2.4"], samples: ["shared.lua"] },
    { versions: ["5.3"], samples: ["shared.lua"] },
  ]) {
    expect(() => sourceVersions(scan, { ...manifest, subsets: [...manifest.subsets, group] })).toThrow();
  }
});

test("invalid release selection fails before trying a compiler", () => {
  expect(() => selectCompilers("5.3")).toThrow("--lua-version");
  expect(() => selectCompilers("all", "luac")).toThrow("single Lua version");
});

function row(path: string, status = "identical", solved = false) {
  return JSON.stringify({ path, status, binary_identical: true, solver: { attempts: solved ? 1 : 0, solved } });
}

test("both variants must match, and solving one or both earns one additional source", () => {
  const report = readRoundtripRows([
    row("debug/a.luac"), row("stripped/a.luac"),
    row("stripped/b.luac", "identical", true), row("debug/b.luac"),
    row("debug/c.luac", "identical", true), row("stripped/c.luac", "identical", true),
    row("debug/d.luac", "identical", true), row("stripped/d.luac", "different"),
    row("debug/e.luac", "different"), row("stripped/e.luac"),
  ].join("\n"));
  expect(summarizeSources(report)).toEqual({ total: 5, exact: 1, additional: 2, score: "1(+2)/5" });
  const common = new Set(["a.lua", "c.lua", "d.lua"]);
  expect(summarizeSources(report, common)?.score).toBe("1(+1)/3");
  expect(summarizeSources(report, new Set(["a.lua", "missing.lua"]))).toBeUndefined();
});

test("omit zero solver gains and never halve unpaired bytecode reports", () => {
  const debug = row("debug/a.luac");
  const stripped = row("stripped/a.luac");
  expect(summarizeSources(readRoundtripRows(debug + "\n" + stripped))?.score).toBe("1/1");
  expect(summarizeSources(readRoundtripRows(debug))).toBeUndefined();
  expect(summarizeSources(readRoundtripRows(debug + "\n" + row("stripped/b.luac")))).toBeUndefined();
  expect(summarizeSources(readRoundtripRows(row("plain.luac")))).toBeUndefined();
  expect(() => readRoundtripRows(row("debug/a.luac", "different", true))).toThrow("Invalid solver");
});
