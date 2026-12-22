import type { DecompileOptions, Deluac } from "../bindings/typescript/dist/wasm.js";
import type { LuaInput } from "./compiler";

export const fileLimit = 4 * 1024 * 1024;

export function checkSize(length: number) {
  if (!length) throw new Error("The input is empty. Select a compiled Lua file.");
  if (length > fileLimit) throw new Error("The playground accepts files up to 4 MiB. Use the CLI for larger files.");
}

export function checkChunk(bytes: Uint8Array) {
  checkSize(bytes.length);
  if (bytes[0] !== 0x1b || bytes[1] !== 0x4c || bytes[2] !== 0x75 || bytes[3] !== 0x61) {
    throw new Error("Expected Lua 5.1–5.5 bytecode. Use Edit Lua or open a UTF-8 .lua file for source text.");
  }
}

export function parsePaste(text: string) {
  if (text.length > fileLimit * 5) throw new Error("Paste at most 4 MiB of decoded bytecode.");
  const compact = text.replace(/\s/g, "");
  const hex = compact.replace(/0x/gi, "").replaceAll(",", "");
  let bytes;
  if (hex && /^[0-9a-f]+$/i.test(hex)) {
    if (hex.length % 2 !== 0) throw new Error("Each hexadecimal byte needs two digits.");
    checkSize(hex.length / 2);
    bytes = new Uint8Array(hex.length / 2);
    for (let i = 0; i < bytes.length; i++) bytes[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  } else {
    if (compact.length > 4 * Math.ceil(fileLimit / 3)) throw new Error("Base64 input exceeds 4 MiB of bytecode.");
    let decoded;
    try {
      decoded = atob(compact);
    } catch {
      throw new Error("Paste hexadecimal byte pairs or Base64 from a compiled Lua file.");
    }
    checkSize(decoded.length);
    bytes = new Uint8Array(decoded.length);
    for (let i = 0; i < bytes.length; i++) bytes[i] = decoded.charCodeAt(i);
  }
  checkChunk(bytes);
  return bytes;
}

export interface Request {
  input: Uint8Array | LuaInput;
  options: DecompileOptions;
}

export function inspect(engine: Deluac, bytes: Uint8Array, options: DecompileOptions) {
  checkChunk(bytes);
  const { dialect, protos, source } = engine.decompileWithMeta(bytes, options);
  return {
    bytes,
    version: dialect.slice(3),
    functions: protos.length,
    source,
    assembly: engine.disassemble(bytes),
  };
}

export type Result = ReturnType<typeof inspect>;
export type Response = { result: Result } | { error: string };
