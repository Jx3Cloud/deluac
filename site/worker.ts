import { createDeluac } from "../bindings/typescript/dist/wasm.js";
import { compile, compilerFile } from "./compiler";
import { inspect, type Request, type Response } from "./playground";

async function load(name: string) {
  const response = await fetch(new URL(name, import.meta.url));
  if (!response.ok) throw new Error(`Could not load ${name} (HTTP ${response.status}).`);
  return WebAssembly.compile(await response.arrayBuffer());
}

let engine: Promise<ReturnType<typeof createDeluac>> | undefined;
const compilers = new Map<string, WebAssembly.Module>();

async function bytecode(input: Request["input"]) {
  if (input instanceof Uint8Array) return input;
  const name = compilerFile(input.version);
  if (!compilers.has(name)) compilers.set(name, await load(name));
  return compile(compilers.get(name)!, input);
}

self.onmessage = async ({ data }: MessageEvent<Request>) => {
  let reply: Response;
  try {
    engine ??= load("./deluac.wasm").then(createDeluac);
    const [sdk, bytes] = await Promise.all([engine, bytecode(data.input)]);
    reply = { result: inspect(sdk, bytes, data.options) };
  } catch (error) {
    const message = error instanceof WebAssembly.RuntimeError
      ? "WebAssembly could not process this input. Try a smaller file or the native CLI."
      : error instanceof Error ? error.message : "Could not read the bytecode.";
    reply = { error: message };
  }
  self.postMessage(reply);
};
