// Check the built declarations in a Node project without lib.dom.
import { readFileSync } from "node:fs";
import {
  decompile, decompileBytes, decompileWithMeta, type ByteOptions, type Dialect, type Prototype,
} from "deluac";
import { createDeluac } from "deluac/wasm";

const lua = createDeluac(readFileSync("deluac.wasm"));
const bytes = readFileSync("chunk.luac");
const dialect: Dialect = lua.detectDialect(bytes);
const protos: Prototype[] = decompileWithMeta(bytes).protos;
const text: string = decompile(bytes, { quoteStyle: "prefer-single", proto: 1 });
const options: ByteOptions = { outputEncoding: "gb18030" };
const encoded: Uint8Array = decompileBytes(bytes, options);
decompile(bytes, { optLevel: 3, header: "function publish(message) end" });

// @ts-expect-error Declarations are passed as text.
decompile(bytes, { header: 5 });

// @ts-expect-error Only decompileBytes accepts an output encoding.
decompile(bytes, options);
// @ts-expect-error Unsupported quoting style.
decompile(bytes, { quoteStyle: "single" });
// @ts-expect-error The decompiler takes a byte array.
lua.decompile("chunk.luac");
