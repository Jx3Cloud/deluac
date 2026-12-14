import { readFileSync } from "node:fs";
import { join } from "node:path";
import { selectCompilers, versions, type LuaVersion } from "./compilers";

const sampleDirectory = join(import.meta.dir, "samples");
const inventory = join(sampleDirectory, "compatibility.json");
const signature = Buffer.from("\x1bLua");

type Compatibility = {
  files: number;
  sources: number;
  subsets: { versions: string[]; samples: string[] }[];
};

// A source shared by multiple releases contributes once. Keep all the paths
// on disk so each package retains its own modules and notices.
export function scanSources(directory: string) {
  const files = Array.from(new Bun.Glob("**/*.lua").scanSync({ cwd: directory, onlyFiles: true }))
    .map(path => process.platform === "win32" ? path.replaceAll("\\", "/") : path).sort();
  const seen = new Set<string>();
  const sources: string[] = [];
  for (const path of files) {
    const bytes = readFileSync(join(directory, path));
    if (bytes.subarray(0, 4).equals(signature)) throw new Error(`Binary chunk in source corpus: ${path}`);
    const hash = new Bun.CryptoHasher("sha256").update(bytes).digest("hex");
    if (!seen.has(hash)) sources.push(path);
    seen.add(hash);
  }
  return { files: files.length, sources };
}

export function sourceVersions(scan: ReturnType<typeof scanSources>, data: Compatibility) {
  if (data.files !== scan.files || data.sources !== scan.sources.length) {
    throw new Error(`Found ${scan.files} Lua files and ${scan.sources.length} distinct sources. Check compatibility.json.`);
  }
  const sources = new Map<string, readonly string[]>(scan.sources.map(path => [path, versions]));
  for (const group of data.subsets) {
    if (group.versions.length >= versions.length || new Set(group.versions).size !== group.versions.length ||
        group.versions.some(v => !versions.some(version => version === v)) || !group.samples.length) {
      throw new Error(`Invalid compatibility group: ${group.versions.join(", ")}`);
    }
    for (const path of group.samples) {
      if (!sources.has(path)) throw new Error(`Unknown source in compatibility.json: ${path}`);
      if (sources.get(path) !== versions) throw new Error(`Duplicate compatibility entry: ${path}`);
      sources.set(path, group.versions);
    }
  }
  return sources;
}

export function loadSamples() {
  return sourceVersions(scanSources(sampleDirectory), JSON.parse(readFileSync(inventory, "utf8")));
}

// Treat only a normal compiler rejection with a source location as a syntax
// mismatch. Missing inputs, broken compilers and signals must fail the run.
function accepts(compiler: string, file: string) {
  const result = Bun.spawnSync([compiler, "-p", file]);
  if (result.success) return true;
  const error = result.stderr.toString().trim();
  if (result.exitCode !== 1 || result.signalCode || !/:\d+:\s/.test(error)) {
    throw new Error(`Failed to check ${file}: ${error || result.signalCode || result.exitCode}`);
  }
  return false;
}

export function samplesFor(sources: ReturnType<typeof loadSamples>, version: LuaVersion, compiler: string) {
  const selected = new Map<string, string>();
  for (const [path, supported] of sources) {
    const file = join(sampleDirectory, path);
    if (supported.includes(version)) selected.set(path, file);
    else if (accepts(compiler, file)) {
      throw new Error(`Lua ${version} now accepts ${path}. Review compatibility.json.`);
    }
  }
  return selected;
}

async function measure() {
  if (Bun.argv.length > 3 || (Bun.argv[2] && Bun.argv[2] !== "--write")) {
    throw new Error("Usage: bun tests/corpus/compatibility.ts [--write]");
  }
  const targets = selectCompilers();
  const { files, sources } = scanSources(sampleDirectory);
  const groups = new Map<string, string[]>();
  for (const path of sources) {
    const accepted = targets.filter(t => accepts(t.path, join(sampleDirectory, path))).map(t => t.version);
    if (accepted.length === targets.length) continue;
    const key = accepted.join(",");
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key)!.push(path);
  }
  const subsets = [...groups].sort(([a], [b]) => a.localeCompare(b)).map(([key, samples]) => ({
    versions: key ? key.split(",") : [], samples,
  }));
  const report = { files, sources: sources.length, subsets };
  const output = JSON.stringify(report, null, 2) + "\n";
  if (Bun.argv[2] === "--write") await Bun.write(inventory, output);
  else if (readFileSync(inventory, "utf8") !== output) throw new Error("Stale LuaRocks compatibility.json");
  console.log(`Checked ${sources.length} Lua sources on ${targets.length} compilers.`);
}

if (import.meta.main) await measure();
