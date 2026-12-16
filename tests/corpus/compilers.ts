import { realpathSync } from "node:fs";
import { basename, dirname, join } from "node:path";

export const compilers = {
  "5.1.2": "luac5.1.2",
  "5.1.5": "luac5.1",
  "5.2.4": "luac5.2",
  "5.3.6": "luac5.3",
  "5.4.9": "luac5.4",
  "5.5.1": "luac5.5",
};

export type LuaVersion = keyof typeof compilers;
export const versions = Object.keys(compilers) as LuaVersion[];

function probe(program: string, expected?: LuaVersion, option = "--luac") {
  const path = Bun.which(program);
  const hint = expected ? `Set ${option} to a Lua ${expected} executable.` : `Check ${option}.`;
  if (!path) throw new Error(`Could not find ${program}. ${hint}`);
  const result = Bun.spawnSync([path, "-v"]);
  const detected = [result.stdout, result.stderr]
    .map(stream => stream.toString().match(/^\s*Lua\s+(\d+\.\d+\.\d+)(?:\s|$)/)?.[1])
    .find(Boolean);
  const version = versions.find(v => v === detected);
  if (!result.success || !version || (expected && version !== expected)) {
    throw new Error(`Expected Lua ${expected ?? versions.join(" or ")} from ${path}, got ${detected ?? "unknown"}.`);
  }
  return { version, path };
}

export function selectInterpreter(version: LuaVersion, compiler: string, program?: string) {
  // Stock builds often have an unversioned lua next to the real luac.
  const native = realpathSync(compiler);
  const sibling = basename(native) === "luac" && Bun.which(join(dirname(native), "lua"));
  const command = program ?? (sibling || compilers[version].replace("luac", "lua"));
  return probe(command, version, "--lua").path;
}

// Check every executable before the first expensive run or report replacement.
export function selectCompilers(requested?: string, program?: string) {
  if (requested === undefined && program) return [probe(program)];
  if (requested === "all" && program) throw new Error("Select a single Lua version when using --luac");
  const selected = versions.filter(v => requested === undefined || requested === "all" || requested === v);
  if (!selected.length) throw new Error(`Expected --lua-version ${versions.join(", ")} or all`);
  return selected.map(version => probe(program ?? compilers[version], version));
}
