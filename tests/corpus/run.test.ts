import { expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { readRoundtripRows, summarizeSources } from "../../tools/roundtrip-report";
import { scanSources, sourceVersions } from "./compatibility";
import { selectCompilers, versions } from "./compilers";
import { officialSamples, officialSuites } from "./official/suites";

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

test("official suites use the nearest published release and share only the 5.1 archive", () => {
  expect(versions.map(v => officialSuites[v].name)).toEqual([
    "lua5.1-tests", "lua5.1-tests", "lua-5.2.2-tests", "lua-5.3.4-tests", "lua-5.4.9-tests", "lua-5.5.1-tests",
  ]);
  const suites = versions.map(v => officialSuites[v]);
  expect(suites.reduce((n, s) => n + s.sources, 0)).toBe(170);
  const archives = new Map(suites.map(s => [s.name, s.sources]));
  expect([...archives.values()].reduce((n, count) => n + count, 0)).toBe(146);
});

test("official downloads and cache hits require the pinned hash and preserve source bytes", async () => {
  const root = mkdtempSync(join(tmpdir(), "deluac-official-"));
  const cache = join(root, "cache");
  const scratch = () => mkdtempSync(join(root, "run-"));
  try {
    const raw = new Uint8Array([45, 45, 32, 255, 10]);
    const archive = await new Bun.Archive({
      "example/all.lua": raw, "example/code.lua": "return 1", "example/libs/example.c": "fixture",
    }, { compress: "gzip" }).bytes();
    const sha256 = new Bun.CryptoHasher("sha256").update(archive).digest("hex");
    const suite = { name: "example", sources: 2, sha256 };
    const path = join(cache, "example.tar.gz");
    const offline = async () => { throw new Error("unexpected download"); };
    const unavailable = async () => new Response(null, { status: 404 });
    await expect(officialSamples(suite, cache, scratch(), unavailable)).rejects.toThrow("HTTP 404");
    await expect(officialSamples(suite, cache, scratch(), offline)).rejects.toThrow(path);
    const bad = async () => new Response("truncated");
    await expect(officialSamples(suite, cache, scratch(), bad)).rejects.toThrow("SHA-256 mismatch");
    expect(await Bun.file(path).exists()).toBeFalse();

    const first = await officialSamples(suite, cache, scratch(), async url => {
      expect(url).toBe("https://www.lua.org/tests/example.tar.gz");
      return new Response(archive);
    });
    expect([...first.keys()]).toEqual(["all.lua", "code.lua"]);
    expect(await Bun.file(first.get("all.lua")!).bytes()).toEqual(raw);
    const cached = await officialSamples(suite, cache, scratch(), offline);
    expect(await Bun.file(cached.get("all.lua")!).bytes()).toEqual(raw);
    await expect(officialSamples({ ...suite, sources: 3 }, cache, scratch(), offline)).rejects.toThrow("3 distinct");
    writeFileSync(path, "truncated");
    await expect(officialSamples(suite, cache, scratch(), offline)).rejects.toThrow("SHA-256 mismatch");
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("official source extraction rejects Lua files outside the suite directory", async () => {
  const root = mkdtempSync(join(tmpdir(), "deluac-official-"));
  try {
    const archive = await new Bun.Archive({ "other/all.lua": "return 42" }).bytes();
    const sha256 = new Bun.CryptoHasher("sha256").update(archive).digest("hex");
    const suite = { name: "example", sources: 1, sha256 };
    const load = officialSamples(suite, join(root, "cache"), root, async () => new Response(archive));
    await expect(load).rejects.toThrow("Unexpected Lua path");
    expect(await Bun.file(join(root, "other/all.lua")).exists()).toBeFalse();
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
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
