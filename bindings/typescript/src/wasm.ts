export type Dialect = "lua5.1" | "lua5.2" | "lua5.3" | "lua5.4" | "lua5.5";

interface SourceOptions {
  /** Zero selects the script. Other IDs select nested function expressions. */
  proto?: number;
  ignoreDebug?: boolean;
  /** Interpretation of Lua string bytes, independent of the output encoding. */
  stringEncoding?: string;
  /** Favor bytecode round trips (0, default) or simplify for readability (3). */
  optLevel?: 0 | 3;
  comment?: "none" | "minimal" | "full";
  namingMode?: "heuristic" | "simple" | "debug-like";
  /** Lua declaration text for heuristic names at optLevel 3. */
  header?: string;
  debugLikeIncludeFunction?: boolean;
  /** Spaces per indentation level, from 0 through 64. */
  indentWidth?: number;
  maxLineLength?: number;
  quoteStyle?: "prefer-double" | "prefer-single" | "min-escape";
  readableStrings?: boolean;
  numberFormat?: "decimal" | "hex";
  tableStyle?: "compact" | "balanced" | "aligned" | "expanded";
  tableAlignCells?: "auto" | "left" | "right";
  tableAlignEq?: boolean;
  tableAlignEqMaxSpaces?: number;
  tableDropIndexKeys?: boolean;
  tableAlignWidth?: number;
  tableAlignStringWidth?: number;
  returnInlineMaxComplexity?: number;
  indexInlineMaxComplexity?: number;
  argsInlineMaxComplexity?: number;
  accessBaseInlineMaxComplexity?: number;
}

export interface DecompileOptions extends SourceOptions {
  outputEncoding?: never;
}

export interface ByteOptions extends SourceOptions {
  /** File encoding for the reconstructed Lua source. Defaults to UTF-8. */
  outputEncoding?: string;
}

export interface Prototype {
  id: number;
  parent: number | null;
  depth: number;
  lineStart: number;
  lineEnd: number;
  params: number;
  isVararg: boolean;
  upvalues: number;
  instrs: number;
}

export interface DecompileResult {
  dialect: Dialect;
  source: string;
  protos: Prototype[];
}

export interface Deluac {
  supportedDialects(): Dialect[];
  detectDialect(bytes: Uint8Array): Dialect;
  decompile(bytes: Uint8Array, options?: DecompileOptions): string;
  decompileBytes(bytes: Uint8Array, options?: ByteOptions): Uint8Array;
  decompileWithMeta(bytes: Uint8Array, options?: DecompileOptions): DecompileResult;
  listProtos(bytes: Uint8Array): Prototype[];
  disassemble(bytes: Uint8Array): string;
}

type Operation = (optionsLength: number) => number;
interface Exports extends WebAssembly.Exports {
  memory: WebAssembly.Memory;
  deluac_input(length: number): number;
  deluac_output(): number;
  deluac_supported_dialects: Operation;
  deluac_detect_dialect: Operation;
  deluac_decompile: Operation;
  deluac_decompile_with_meta: Operation;
  deluac_list_protos: Operation;
  deluac_disassemble: Operation;
}

const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true });
const empty = new Uint8Array();

// Node projects can omit lib.dom, which declares WebAssembly.Module in TypeScript.
type CompiledModule = typeof globalThis extends {
  WebAssembly: { Module: { prototype: infer M } };
} ? M : never;

/** Create an independent instance from a Cargo-built module without loading any files. */
export function createDeluac(module: ArrayBuffer | Uint8Array<ArrayBuffer> | CompiledModule): Deluac {
  const compiled = module instanceof WebAssembly.Module ? module : new WebAssembly.Module(module);
  const wasm = new WebAssembly.Instance(compiled).exports as Exports;
  if (typeof wasm.deluac_input !== "function") {
    throw new TypeError("Expected a deluac module built with the wasm-api feature");
  }

  function invoke(op: Operation, bytes: Uint8Array, options?: ByteOptions): Uint8Array {
    if (!(bytes instanceof Uint8Array)) throw new TypeError("Expected Lua bytecode as Uint8Array");
    if (options !== undefined && (!options || typeof options !== "object" || Array.isArray(options))) {
      throw new TypeError("Expected an options object");
    }
    const prefix = options === undefined ? empty : encoder.encode(JSON.stringify(options));
    const length = prefix.length + bytes.length;
    if (length > 0x7fffffff) throw new RangeError("Input exceeds the Wasm buffer limit");

    const offset = wasm.deluac_input(length) >>> 0;
    const input = new Uint8Array(wasm.memory.buffer, offset, length);
    input.set(prefix);
    input.set(bytes, prefix.length);

    // Either allocation can grow memory, invalidating the previous view.
    const size = op(prefix.length);
    const start = wasm.deluac_output() >>> 0;
    const result = new Uint8Array(wasm.memory.buffer, start, Math.abs(size));
    if (size < 0) throw new Error(decoder.decode(result));
    return result;
  }

  function render(op: Operation, bytes: Uint8Array, options?: DecompileOptions): string {
    if (options?.outputEncoding !== undefined) {
      throw new TypeError("Use decompileBytes to select an outputEncoding");
    }
    return decoder.decode(invoke(op, bytes, options));
  }

  return {
    supportedDialects: () => JSON.parse(render(wasm.deluac_supported_dialects, empty)),
    detectDialect: bytes => render(wasm.deluac_detect_dialect, bytes.subarray(0, 6)) as Dialect,
    decompile: (bytes, options) => render(wasm.deluac_decompile, bytes, options),
    // The exchange buffer belongs to Wasm and is reused on the very next call.
    decompileBytes: (bytes, options) => invoke(wasm.deluac_decompile, bytes, options).slice(),
    decompileWithMeta: (bytes, options) =>
      JSON.parse(render(wasm.deluac_decompile_with_meta, bytes, options)),
    listProtos: bytes => JSON.parse(render(wasm.deluac_list_protos, bytes)),
    disassemble: bytes => render(wasm.deluac_disassemble, bytes),
  };
}
