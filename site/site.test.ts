import { expect, test } from "bun:test";
import { readdir } from "node:fs/promises";
import { createDeluac } from "../bindings/typescript/dist/wasm.js";
import { compile, compilerFile, versions, type Version } from "./compiler";
import { examples } from "./examples";
import { checkChunk, checkSize, fileLimit, inspect, parsePaste } from "./playground";

const dist = new URL("./dist/", import.meta.url);
async function load(name: string) {
  return WebAssembly.compile(await Bun.file(new URL(name, dist)).arrayBuffer());
}
const module = await load("deluac.wasm");
const engine = createDeluac(module);
const compilers = new Map<Version, WebAssembly.Module>();
for (const version of versions) compilers.set(version, await load(compilerFile(version)));

function bytecode(source: string, version: Version = "5.4", stripped = false) {
  return compile(compilers.get(version)!, { source, version, stripped });
}

test("the page covers exactly the SDK dialects", () => {
  expect(WebAssembly.Module.imports(module)).toEqual([]);
  expect(engine.supportedDialects()).toEqual(versions.map(version => `lua${version}` as const));
});

for (const item of examples) {
  test(`${item.name} compiles and decompiles in both modes for every version`, () => {
    for (const version of versions) {
      const bytes = bytecode(item.source, version, item.stripped);
      for (const optLevel of [0, 3] as const) {
        const header = optLevel === 3 ? item.header : undefined;
        const result = inspect(engine, bytes, {
          optLevel, comment: "none", indentWidth: 2, stringEncoding: "auto", header,
        });
        expect(result.version).toBe(version);
        expect(result.source.length).toBeGreaterThan(10);
        expect(result.assembly).toContain("function main");
        expect(result.functions).toBeGreaterThanOrEqual(1);
        expect(engine.detectDialect(bytecode(result.source, version))).toBe(`lua${version}`);
        if (item.stripped) expect(result.assembly).not.toContain("=playground");
        if (header) expect(result.source).toContain("local x, y = pointer.position()");
      }
    }
  });
}

test("compilers accept only text, respect version syntax and never call compiled functions", () => {
  for (const version of versions) {
    expect(() => bytecode("\x1bLua", version)).toThrow("Expected Lua text");
    expect(() => bytecode("local = ;", version)).toThrow("playground:1");
    expect(engine.decompile(bytecode('error("never executed")', version))).toContain("never executed");
    const stripped = bytecode("local secret = f()\nreturn secret", version, true);
    expect(engine.disassemble(stripped)).not.toContain("secret");
  }
  expect(() => bytecode("return 3 // 2", "5.2")).toThrow();
  expect(engine.decompile(bytecode("return 3 // 2", "5.3"))).toContain("return 1");
  expect(() => bytecode("a".repeat(512 * 1024 + 1))).toThrow("512 KiB");
});

const fibonacci = bytecode(examples[0].source);

test("the default example exposes a real difference between modes", () => {
  expect(engine.decompile(fibonacci, { optLevel: 0 })).toContain("local sum =");
  expect(engine.decompile(fibonacci, { optLevel: 3 })).toContain("return fibonacci(n - 1) + fibonacci(n - 2)");
});

test("hex and Base64 input preserve every byte", () => {
  const hex = Array.from(fibonacci, byte => byte.toString(16).padStart(2, "0"));
  expect(parsePaste(Buffer.from(fibonacci).toString("base64") + "\n")).toEqual(fibonacci);
  expect(parsePaste(hex.join(" "))).toEqual(fibonacci);
  expect(parsePaste(hex.map(x => "0x" + x).join(",\n"))).toEqual(fibonacci);
});

test("bad input fails without affecting the next call", () => {
  expect(() => checkChunk(new Uint8Array())).toThrow("empty");
  expect(() => checkSize(fileLimit + 1)).toThrow("4 MiB");
  expect(() => parsePaste("1b4")).toThrow("two digits");
  expect(() => parsePaste("hello!")).toThrow("Base64");
  expect(() => parsePaste("0004")).toThrow("Lua");
  expect(() => inspect(engine, parsePaste("1b4c756154"), {})).toThrow();
  expect(engine.decompile(fibonacci)).toContain("fibonacci");
});

test("the static build ships only browser assets using project-relative URLs", async () => {
  const assets = [
    "index.html", "app.js", "worker.js", "deluac.wasm", "styles.css",
    "cat.svg", "icons.svg", "examples.svg", "moonrise.png",
    "inter.woff2", "jetbrains-mono.woff2", "licenses.txt", ...versions.map(compilerFile),
  ];
  expect((await readdir(dist)).sort()).toEqual(assets.sort());
  const html = await Bun.file(new URL("index.html", dist)).text();
  expect(html).not.toContain("{{");
  expect(html).not.toMatch(/(?:src|href)="\//);
  expect(html).not.toMatch(/<(?:img|script|link|use)\b[^>]*(?:src|href)="https?:/);
  for (const { id } of examples) expect(html).toContain(`data-example="${id}"`);
  const notices = await Bun.file(new URL("licenses.txt", dist)).text();
  for (const version of versions) expect(notices).toContain("Lua " + version);
  for (const name of ["deluac", "encoding_rs", "wasi-libc", "inter", "jetbrains-mono"]) {
    expect(notices).toContain(name);
  }
});
