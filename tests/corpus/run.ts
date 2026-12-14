import { mkdir, mkdtemp, rename, rm } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { assignmentSamples } from "./generated/assignments";
import { generatedSamples } from "./generated/cases";
import generatedLua512Differences from "./generated/known-differences-5.1.2.json";
import generatedLua524Differences from "./generated/known-differences-5.2.4.json";
import generatedLua536Differences from "./generated/known-differences-5.3.6.json";
import generatedDifferences from "./generated/known-differences.json";
import { differenceKinds, readRoundtripRows, type DifferenceCounts } from "../../tools/roundtrip-report";
import sampleLua512Differences from "./samples/known-differences-5.1.2.json";
import sampleLua524Differences from "./samples/known-differences-5.2.4.json";
import sampleLua536Differences from "./samples/known-differences-5.3.6.json";
import sampleDifferences from "./samples/known-differences.json";

const project = resolve(import.meta.dir, "../..");
const working = join(project, "target/corpus");
const sampleDirectory = join(import.meta.dir, "samples");
const defaultLuaVersion = "5.1.5";
const common51 = { generated: generatedDifferences, luarocks: sampleDifferences };
const compilers = {
  "5.1.2": {
    program: "luac5.1.2",
    baselines: [common51, { generated: generatedLua512Differences, luarocks: sampleLua512Differences }],
  },
  "5.1.5": { program: "luac5.1", baselines: [common51] },
  "5.2.4": {
    program: "luac5.2",
    baselines: [{ generated: generatedLua524Differences, luarocks: sampleLua524Differences }],
  },
  "5.3.6": {
    program: "luac5.3",
    baselines: [{ generated: generatedLua536Differences, luarocks: sampleLua536Differences }],
  },
};

type Differences = {
  prototypes: string[];
  counts: DifferenceCounts;
};

type SourceCorpus = "luarocks" | "generated";
type LuaVersion = keyof typeof compilers;
type DifferenceGroup = Differences & { samples: string[] };
type RoundtripInput = { chunks: string; expected?: Map<string, Differences> };

const exact: Differences = {
  prototypes: [],
  counts: { signature: 0, instructions: 0, constants: 0, child_count: 0 },
};

function readBaseline(groups: DifferenceGroup[]) {
  const baseline = new Map<string, Differences>();
  for (const { samples, prototypes, counts } of groups) {
    for (const path of samples) {
      if (baseline.has(path)) throw new Error(`Duplicate baseline entry ${path}`);
      baseline.set(path, { prototypes, counts });
    }
  }
  return baseline;
}

function sampleBaseline(corpus: SourceCorpus, version: LuaVersion) {
  // A patch release can override specific cases from a shared baseline.
  const baseline = new Map<string, Differences>();
  for (const layer of compilers[version].baselines) {
    for (const [path, differences] of readBaseline(layer[corpus])) baseline.set(path, differences);
  }
  return baseline;
}

async function compileSamples(scratch: string, compiler: string, corpus: SourceCorpus, version: LuaVersion, seed?: number) {
  const chunks = join(scratch, "chunks");
  const samples = new Map<string, string>();
  const directories = new Set<string>();
  async function prepareParent(file: string) {
    const directory = dirname(file);
    if (directories.has(directory)) return;
    await mkdir(directory, { recursive: true });
    directories.add(directory);
  }

  if (corpus === "generated") {
    const programs = seed === undefined ? generatedSamples() : assignmentSamples(seed);
    for (const { path, source } of programs) {
      if (samples.has(path)) throw new Error(`Duplicate corpus sample ${path}`);
      const file = join(scratch, "sources", path);
      await prepareParent(file);
      await Bun.write(file, source);
      samples.set(path, file);
    }
  } else {
    for (const file of new Bun.Glob("**/*.lua").scanSync({ cwd: sampleDirectory, onlyFiles: true })) {
      const path = process.platform === "win32" ? file.replaceAll("\\", "/") : file;
      samples.set(path, join(sampleDirectory, path));
    }
  }
  if (!samples.size) throw new Error("No Lua samples found in the selected corpus");

  // Seeded programs always require an exact match on the first run.
  const baseline = seed === undefined ? sampleBaseline(corpus, version) : new Map<string, Differences>();
  for (const path of baseline.keys()) {
    if (!samples.has(path)) throw new Error(`Baseline refers to missing sample ${path}`);
  }

  const expected = new Map<string, Differences>();
  for (const variant of ["debug", "stripped"]) {
    const flags = variant === "stripped" ? ["-s"] : [];
    for (const [sample, source] of samples) {
      const path = `${variant}/${sample}c`;
      const output = join(chunks, path);
      await prepareParent(output);
      const result = Bun.spawnSync([compiler, ...flags, "-o", output, source]);
      if (!result.success) throw new Error(`Compile ${path}: ${result.stderr.toString().trim()}`);
      expected.set(path, baseline.get(sample) ?? exact);
    }
  }
  return { chunks, expected };
}

function readReport(text: string) {
  const reports = new Map<string, Differences>();
  for (const [path, row] of readRoundtripRows(text)) {
    if (!row.binary_identical || (row.status !== "identical" && row.status !== "different")) {
      throw new Error(`${path}: incompatible round trip (${row.status})`);
    }
    const { differences, prototype_differences: prototypes } = row;
    if (!prototypes || !differences || differenceKinds.some((kind) => !Number.isInteger(differences[kind]))) {
      throw new Error(`${path}: expected a report from --roundtrip-details`);
    }
    reports.set(path, {
      prototypes: prototypes.map(({ prototype }) => prototype),
      counts: differences,
    });
  }
  return reports;
}

function checkRegression(actual: Map<string, Differences>, expected: Map<string, Differences>) {
  const failures = [];
  for (const [path, baseline] of expected) {
    const entry = actual.get(path);
    if (!entry) {
      failures.push(`${path}: missing chunk`);
      continue;
    }
    const newPrototypes = entry.prototypes.filter((prototype) => !baseline.prototypes.includes(prototype));
    if (newPrototypes.length) failures.push(`${path}: newly differing prototypes ${newPrototypes.join(", ")}`);
    for (const kind of differenceKinds) {
      if (entry.counts[kind] > baseline.counts[kind]) {
        failures.push(`${path}: ${kind} differences rose from ${baseline.counts[kind]} to ${entry.counts[kind]}`);
      }
    }
  }
  for (const path of actual.keys()) {
    if (!expected.has(path)) failures.push(`${path}: unexpected chunk`);
  }
  if (failures.length) throw new Error(failures.join("\n"));
}

async function runRoundtrip(
  report: string,
  compiler: { program: string; release?: LuaVersion } | undefined,
  prepare: (scratch: string) => RoundtripInput | Promise<RoundtripInput>,
  solve = false,
) {
  await mkdir(working, { recursive: true });
  const scratch = await mkdtemp(join(working, "run-"));
  const output = join(working, report);
  try {
    const { chunks, expected } = await prepare(scratch);
    const child = Bun.spawn([
      "cargo", "run", "--quiet", "--locked", "--release", "--",
      "--roundtrip", "--roundtrip-details",
      ...(solve ? ["--solve"] : []),
      ...(compiler ? ["--luac", compiler.program] : []),
      ...(compiler?.release ? ["--lua-version", compiler.release] : []),
      chunks,
    ], { cwd: project, stdout: "pipe", stderr: "inherit" });
    const text = await new Response(child.stdout).text();
    const exit = await child.exited;
    const staged = join(scratch, "report.jsonl");
    await Bun.write(staged, text);
    await rename(staged, output);
    console.log(`Report ${output}`);
    if (exit !== 0) throw new Error(`Round-trip command exited with status ${exit}`);

    const actual = readReport(text);
    if (expected) checkRegression(actual, expected);
    const identical = [...actual.values()].filter(({ prototypes }) => prototypes.length === 0).length;
    console.log(`${identical}/${actual.size} exact recompilations${expected ? ", baseline passed" : ""}.`);
  } finally {
    await rm(scratch, { recursive: true, force: true });
  }
}

async function runFixtures() {
  const child = Bun.spawn([
    "cargo", "test", "--quiet", "--locked", "--test", "roundtrip", "--", "--nocapture",
  ], { cwd: project, stdout: "inherit", stderr: "inherit" });
  const exit = await child.exited;
  if (exit !== 0) throw new Error(`Fixture tests exited with status ${exit}`);
}

const usage = `bun tests/corpus/run.ts <luarocks|generated|all> [--lua-version ${Object.keys(compilers).join("|")}|all] [--luac PROGRAM] [--solve]
bun tests/corpus/run.ts generated --seed UINT32 [--lua-version ${Object.keys(compilers).join("|")}|all] [--luac PROGRAM] [--solve]
bun tests/corpus/run.ts fixtures
bun tests/corpus/run.ts bytecode PATH [--luac PROGRAM] [--baseline REPORT.jsonl] [--solve]`;

async function main() {
  const { positionals, values } = parseArgs({ allowPositionals: true, options: {
    chunks: { type: "string" },
    luac: { type: "string" },
    "lua-version": { type: "string" },
    seed: { type: "string" },
    solve: { type: "boolean" },
    baseline: { type: "string" },
    help: { type: "boolean", short: "h" },
  } });
  if (values.help) {
    console.log(usage);
    return;
  }

  const [corpus = values.chunks !== undefined ? "bytecode" : "", input, ...extra] = positionals;
  const compiler = values.luac && /[/\\]/.test(values.luac) ? resolve(values.luac) : values.luac;
  const requestedVersion = values["lua-version"];
  let seed: number | undefined;
  if (values.seed !== undefined) {
    if (corpus !== "generated") throw new Error("--seed requires the generated corpus");
    if (!/^\d+$/.test(values.seed) || Number(values.seed) > 0xffffffff) {
      throw new Error("--seed must be a decimal integer between 0 and 4294967295");
    }
    seed = Number(values.seed);
  }
  if (compiler === "" || values.baseline === "") throw new Error("Options require a nonempty path");
  if (extra.length || (input !== undefined && corpus !== "bytecode")) throw new Error(usage);
  if (corpus === "bytecode") {
    if (requestedVersion !== undefined) throw new Error("Select the bytecode compiler with --luac");
    if (input !== undefined && values.chunks !== undefined) throw new Error("Provide one bytecode path");
    const path = input ?? values.chunks;
    if (!path) throw new Error("The bytecode corpus requires a file or directory");
    const report = `external${values.baseline ? "-current" : ""}${values.solve ? "-solved" : ""}.jsonl`;
    if (values.baseline && resolve(values.baseline) === join(working, report)) {
      throw new Error("Move the baseline report to a separate path before comparing");
    }
    const expected = values.baseline ? readReport(await Bun.file(values.baseline).text()) : undefined;
    const selected = compiler ? { program: compiler } : undefined;
    await runRoundtrip(report, selected, () => ({ chunks: resolve(path), expected }), values.solve);
    return;
  }
  if (values.baseline !== undefined || values.chunks !== undefined) {
    throw new Error("--baseline and --chunks require a bytecode run");
  }
  if (corpus === "fixtures") {
    if (compiler !== undefined || requestedVersion !== undefined || values.solve) {
      throw new Error("The fixtures corpus uses the bundled Lua 5.1.5 compiler");
    }
    await runFixtures();
    return;
  }
  if (corpus !== "luarocks" && corpus !== "generated" && corpus !== "all") throw new Error(usage);

  const requested = requestedVersion ?? defaultLuaVersion;
  if (requested === "all" && compiler) throw new Error("Select a single Lua version when using --luac");
  const versions = (Object.keys(compilers) as LuaVersion[]).filter(v => requested === "all" || requested === v);
  if (!versions.length) throw new Error(usage);
  const sources: SourceCorpus[] = corpus === "all" ? ["luarocks", "generated"] : [corpus];
  for (const version of versions) {
    const sourceProgram = compiler ?? compilers[version].program;
    const sourceCompiler = Bun.which(sourceProgram);
    if (!sourceCompiler) throw new Error(`Could not find ${sourceProgram}. Set --luac to a Lua ${version} compiler.`);
    const probe = Bun.spawnSync([sourceCompiler, "-v"]);
    const detectedVersion = [probe.stdout, probe.stderr]
      .map(stream => stream.toString().match(/^\s*Lua\s+(\d+\.\d+\.\d+)(?:\s|$)/)?.[1])
      .find(Boolean);
    if (!probe.success || detectedVersion !== version) {
      throw new Error(`Expected Lua ${version} from ${sourceCompiler}. Set --luac to a matching compiler.`);
    }
    for (const name of sources) {
      const suite = seed === undefined ? name : `assignments-${seed}`;
      console.log(`Running ${suite} corpus with Lua ${version}`);
      const reportName = version === defaultLuaVersion ? suite : `${suite}-${version}`;
      await runRoundtrip(
        `${reportName}${values.solve ? "-solved" : ""}.jsonl`,
        { program: sourceCompiler, release: version },
        (scratch) => compileSamples(scratch, sourceCompiler, name, version, seed),
        values.solve,
      );
    }
  }
  if (corpus === "all") {
    console.log("Running fixtures corpus");
    await runFixtures();
  }
}

await main().catch((error: Error) => {
  console.error(error.message);
  process.exitCode = 1;
});
