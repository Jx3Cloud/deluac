export const versions = ["5.1", "5.2", "5.3", "5.4", "5.5"] as const;
export type Version = typeof versions[number];

export function compilerFile(version: Version) {
  return `luac${version.replace(".", "")}.wasm`;
}

export interface LuaInput {
  source: string;
  version: Version;
  stripped: boolean;
}

interface Compiler extends WebAssembly.Exports {
  memory: WebAssembly.Memory;
  _initialize(): void;
  buffer(): number;
  compile(length: number, strip: number): number;
}

export function compile(module: WebAssembly.Module, { source, stripped }: LuaInput) {
  const bytes = new TextEncoder().encode(source);
  if (bytes.length > 512 * 1024) throw new Error("Lua source is limited to 512 KiB. Use the CLI for larger files.");
  // The linker retains some libc imports. Give each compilation fresh memory
  // and no access to host files, process state or a live clock.
  const unavailable = () => 52; // __WASI_ERRNO_NOSYS
  const { exports } = new WebAssembly.Instance(module, {
    wasi_snapshot_preview1: {
      clock_time_get: unavailable, poll_oneoff: unavailable, fd_close: unavailable,
      fd_prestat_get: unavailable, fd_prestat_dir_name: unavailable, fd_read: unavailable,
      fd_seek: unavailable, fd_write: unavailable,
      proc_exit() { throw new Error("The Lua compiler stopped unexpectedly."); },
    },
  });
  const compiler = exports as Compiler;
  compiler._initialize();
  const start = compiler.buffer();
  new Uint8Array(compiler.memory.buffer, start, bytes.length).set(bytes);
  const length = compiler.compile(bytes.length, Number(stripped));
  const output = new Uint8Array(compiler.memory.buffer, start, Math.abs(length));
  if (length < 0) throw new Error(new TextDecoder().decode(output));
  return output.slice();
}
