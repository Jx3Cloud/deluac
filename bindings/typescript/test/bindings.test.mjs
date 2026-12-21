import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  decompile, decompileBytes, decompileWithMeta, detectDialect, disassemble, listProtos, supportedDialects,
} from "deluac";
import { createDeluac } from "deluac/wasm";

// Stripped luac5.4 output for `return function(n) return n + 42, "hello" end`.
const chunk = Buffer.from(
  "1b4c7561540019930d0a1a0a04080878560000000000000000000000287740018080800001028451" +
  "0000004f000000460002014600010180810100008180818101000385950000a92f00a90603010000" +
  "c6000300c700010081048668656c6c6f80808080808080808080", "hex",
);
// Stripped luac5.1 output for `return "\214\208"`.
const legacy = Buffer.from(
  "1b4c7561510001040804080000000000000000000000000000000000000002020300000001000000" +
  "1e0000011e00800001000000040300000000000000d6d00000000000000000000000000000000000", "hex",
);

test("readable naming accepts declaration text per request", () => {
  // Stripped luac5.4 output for `return function(v) publish(v) end`.
  const bytes = Buffer.from(
    "1b4c7561540019930d0a1a0a04080878560000000000000000000000287740018080800001028451" +
    "0000004f0000004600020146000101808101000081808181010003848b00000000010000c4000201" +
    "c70001008104887075626c69736881000000808080808080808080", "hex",
  );
  const header = "function publish(message) end";
  const options = { optLevel: 3, header };
  const text = decompile(bytes, options);
  assert.match(text, /function\(message\).*publish\(message\)/s);
  assert.equal(decompileWithMeta(bytes, options).source, text);
  assert.equal(decompileBytes(bytes, options).toString(), new TextEncoder().encode(text).toString());
  assert.equal(decompile(bytes, { header }), decompile(bytes));
  assert.throws(() => decompile(bytes, { header: "publish(1)" }), /header line 1/);
  assert.doesNotMatch(decompile(bytes, { optLevel: 3 }), /message/);
});

test("the package loads the Cargo artifact without host imports", () => {
  const wasm = readFileSync(new URL(import.meta.resolve("deluac/deluac.wasm")));
  const module = new WebAssembly.Module(wasm);
  assert.deepEqual(WebAssembly.Module.imports(module), []);
  const left = createDeluac(wasm);
  const right = createDeluac(module);
  assert.equal(left.decompile(chunk), right.decompile(chunk));
  assert.equal(left.decompile(legacy), decompile(legacy));
  assert.throws(() => createDeluac(Uint8Array.of(0, 97, 115, 109, 1, 0, 0, 0)), /wasm-api/);
});

test("the browser entry loads the adjacent module with the same API as Node", async () => {
  const fetch = globalThis.fetch;
  try {
    globalThis.fetch = async url => {
      assert.equal(url.href, import.meta.resolve("deluac/deluac.wasm"));
      return new Response(readFileSync(url));
    };
    const browser = await import("../dist/browser.js");
    assert.deepEqual(Object.keys(browser).sort(), Object.keys(await import("deluac")).sort());
    assert.deepEqual(browser.decompileWithMeta(chunk), decompileWithMeta(chunk));
  } finally {
    globalThis.fetch = fetch;
  }
});

test("header detection works on subarrays and does not require a full chunk", () => {
  const dialects = ["lua5.1", "lua5.2", "lua5.3", "lua5.4", "lua5.5"];
  assert.deepEqual(supportedDialects(), dialects);
  for (const [i, dialect] of dialects.entries()) {
    const bytes = Uint8Array.of(0, 0x1b, 76, 117, 97, 0x51 + i, 0, 0);
    assert.equal(detectDialect(bytes.subarray(1, 7)), dialect);
    assert.throws(() => decompile(bytes.subarray(1, 7)), /width|header|truncated|invalid/i);
  }
  assert.throws(() => detectDialect(chunk.subarray(0, 5)), /truncated Lua header/);
  assert.throws(() => detectDialect(new Uint8Array()), /missing Lua signature/);
});

test("decompilation and inspection agree on root and child IDs", () => {
  const opts = { quoteStyle: "prefer-single", numberFormat: "hex", indentWidth: 4 };
  const { source, dialect, protos } = decompileWithMeta(chunk, opts);
  assert.equal(dialect, "lua5.4");
  assert.equal(source, decompile(chunk, opts));
  assert.match(source, /return function\(.*0x2a, 'hello'/);
  assert.match(decompile(chunk), /42, "hello"/);
  assert.deepEqual(protos, listProtos(chunk));
  assert.deepEqual(protos.map(p => [p.id, p.parent, p.depth, p.params]), [[0, null, 0, 0], [1, 0, 1, 1]]);
  assert.match(decompile(chunk, { ...opts, proto: 1 }), /^function\(arg1\)\n    return arg1 \+ 0x2a, 'hello'/);
  assert.match(disassemble(chunk), /RETURN/);
});

test("source bytes survive later calls and have a separate output codec", () => {
  const options = { stringEncoding: "gb18030" };
  const source = decompileBytes(legacy, { ...options, outputEncoding: "gb18030" });
  assert.match(decompile(legacy, options), /\\214\\208.*中/);
  assert.match(decompile(legacy, { readableStrings: false }), /\\214\\208/);
  assert.throws(() => decompile(legacy, { outputEncoding: "gb18030" }), /decompileBytes/);
  assert.throws(() => decompileBytes(legacy, { outputEncoding: "utf-16" }), /ASCII-compatible/);
  assert.throws(() => decompile(new Uint8Array(2 ** 21)), /missing Lua signature/);
  assert.deepEqual(source, Uint8Array.from(Buffer.from('return "\xd6\xd0"\n', "latin1")));
  assert.deepEqual(decompileBytes(chunk), new TextEncoder().encode(decompile(chunk)));
});

test("errors do not poison the next call", () => {
  assert.throws(() => decompile("invalid"), /Uint8Array/);
  assert.throws(() => decompile(chunk, { proto: 2 }), /prototype 2/);
  assert.throws(() => decompile(chunk, { indentWidth: 65 }), /indent width/);
  for (const opts of [
    { optLevel: 1 }, { quoteStyle: "weird" }, { readableStrings: 0 }, { proto: -1 },
    { maxLineLength: 0 }, { tableAlignWidth: 1.5 }, { tableStyle: null }, { ignored: true },
  ]) {
    assert.throws(() => decompile(chunk, opts), /invalid value|unknown option/);
  }
  assert.throws(() => decompile(chunk.subarray(0, -1)));
  assert.match(decompile(chunk, { optLevel: 3, ignoreDebug: true }), /^return function\(arg1\)\n  return/);
  assert.match(decompile(chunk), /^return function\(arg1\) return/);
});
