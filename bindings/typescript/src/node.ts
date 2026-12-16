import { readFileSync } from "node:fs";
import { createDeluac } from "./wasm.js";

const module = readFileSync(new URL("./deluac.wasm", import.meta.url));
export type * from "./wasm.js";
export const {
  supportedDialects, detectDialect, decompile, decompileBytes, decompileWithMeta, listProtos, disassemble,
} = createDeluac(module);
