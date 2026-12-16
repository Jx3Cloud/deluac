import { createDeluac } from "./wasm.js";

const response = await fetch(new URL("./deluac.wasm", import.meta.url));
if (!response.ok) throw new Error(`Could not load deluac.wasm (HTTP ${response.status})`);
const module = await WebAssembly.compile(await response.arrayBuffer());
export type * from "./wasm.js";
export const {
  supportedDialects, detectDialect, decompile, decompileBytes, decompileWithMeta, listProtos, disassemble,
} = createDeluac(module);
