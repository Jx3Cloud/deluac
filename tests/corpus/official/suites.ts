import { mkdir, rename } from "node:fs/promises";
import { join } from "node:path";
import { scanSources } from "../compatibility";
import type { LuaVersion } from "../compilers";

type TestSuite = { name: string; sha256: string; sources: number };

const lua51 = {
  name: "lua5.1-tests", sources: 24,
  sha256: "49e4ca6561f82ea605908c5041ab5fad66ed9930fa0686675bd51b02767f18ad",
};

// https://www.lua.org/tests/ recommends the closest patch in the
// same release line when the exact test suite is unavailable.
export const officialSuites = {
  "5.1.2": lua51,
  "5.1.5": lua51,
  "5.2.4": {
    name: "lua-5.2.2-tests", sources: 27,
    sha256: "07c1071c66d9cb4dc80200ed430fc21ebbbccf1f55148b87eb0b9522932e4eb6",
  },
  "5.3.6": {
    name: "lua-5.3.4-tests", sources: 28,
    sha256: "b80771238271c72565e5a1183292ef31bd7166414cd0d43a8eb79845fa7f599f",
  },
  "5.4.9": {
    name: "lua-5.4.9-tests", sources: 33,
    sha256: "7d971845f545ffc09fbb3128a86b2c6524161c70d0fdf0154a16e8c00c343fca",
  },
  "5.5.1": {
    name: "lua-5.5.1-tests", sources: 34,
    sha256: "da07b543872dc0bb2ff12aabd0c248578d78df3eb6b67efdc537a46d455c7f31",
  },
} satisfies Record<LuaVersion, TestSuite>;

async function fetchArchive(url: string) {
  console.log(`Downloading ${url}`);
  return fetch(url);
}

export async function officialSamples(
  suite: TestSuite, cache: string, scratch: string,
  download: (url: string) => Promise<Response> = fetchArchive,
) {
  const archive = `${suite.name}.tar.gz`;
  const path = join(cache, archive);
  const file = Bun.file(path);
  const cached = await file.exists();
  let bytes: ArrayBuffer;
  if (cached) {
    bytes = await file.arrayBuffer();
  } else {
    const url = `https://www.lua.org/tests/${archive}`;
    try {
      const response = await download(url);
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      bytes = await response.arrayBuffer();
    } catch (error) {
      throw new Error(`Cannot download ${url} (${error}). For offline use, place the archive at ${path}.`);
    }
  }

  const digest = new Bun.CryptoHasher("sha256").update(bytes).digest("hex");
  if (digest !== suite.sha256) {
    throw new Error(`SHA-256 mismatch for ${cached ? path : archive}. Expected ${suite.sha256}, got ${digest}.`);
  }
  if (!cached) {
    // Concurrent runs must never read a partial archive.
    await mkdir(cache, { recursive: true });
    const staged = join(scratch, archive);
    await Bun.write(staged, bytes);
    await rename(staged, path);
  }

  const directory = join(scratch, "sources");
  await mkdir(directory);
  const prefix = `${suite.name}/`;
  for (const [entry, data] of await new Bun.Archive(bytes).files()) {
    if (!entry.endsWith(".lua")) continue;
    const name = entry.slice(prefix.length);
    if (!entry.startsWith(prefix) || !/^[\w-]+\.lua$/.test(name)) {
      throw new Error(`Unexpected Lua path in ${archive}: ${entry}`);
    }
    // Some tests contain non-UTF-8 bytes. Give luac the original bytes.
    await Bun.write(join(directory, name), data);
  }
  const { files, sources } = scanSources(directory);
  if (files !== suite.sources || sources.length !== suite.sources) {
    throw new Error(`Expected ${suite.sources} distinct sources in ${archive}, found ${sources.length} in ${files} files.`);
  }
  return new Map(sources.map(name => [name, join(directory, name)]));
}
