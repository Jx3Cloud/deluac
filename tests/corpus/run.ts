import { mkdir, mkdtemp, rename, rm } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { assignmentSamples } from "./generated/assignments";
import { generatedSamples } from "./generated/cases";
import { checkReadableExamples } from "./generated/readable";
import generatedLua512Differences from "./generated/known-differences-5.1.2.json";
import generatedLua524Differences from "./generated/known-differences-5.2.4.json";
import generatedLua536Differences from "./generated/known-differences-5.3.6.json";
import generatedLua549Differences from "./generated/known-differences-5.4.9.json";
import generatedLua551Differences from "./generated/known-differences-5.5.1.json";
import generatedDifferences from "./generated/known-differences.json";
import {
  checkReadable, differenceKinds, readRoundtripRows, summarizeReadability, summarizeSources, type DifferenceCounts, type Report,
} from "../../tools/roundtrip-report";
import { selectCompilers, selectInterpreter, versions, type LuaVersion } from "./compilers";
import { loadSamples, samplesFor } from "./compatibility";
import { officialSamples, officialSuites } from "./official/suites";
import officialLua512Differences from "./official/known-differences-5.1.2.json";
import officialLua515Differences from "./official/known-differences-5.1.5.json";
import officialLua524Differences from "./official/known-differences-5.2.4.json";
import officialLua536Differences from "./official/known-differences-5.3.6.json";
import officialLua549Differences from "./official/known-differences-5.4.9.json";
import officialLua551Differences from "./official/known-differences-5.5.1.json";
import sampleLua512Differences from "./samples/known-differences-5.1.2.json";
import sampleLua524Differences from "./samples/known-differences-5.2.4.json";
import sampleLua536Differences from "./samples/known-differences-5.3.6.json";
import sampleLua549Differences from "./samples/known-differences-5.4.9.json";
import sampleLua551Differences from "./samples/known-differences-5.5.1.json";
import sampleDifferences from "./samples/known-differences.json";

const project = resolve(import.meta.dir, "../..");
const working = join(project, "target/corpus");
// Retain the original report paths for existing 5.1.5 consumers.
const legacyVersion = "5.1.5";
const baselines = {
  "5.1.2": {
    generated: [generatedDifferences, generatedLua512Differences],
    luarocks: [sampleLua512Differences],
    official: [officialLua512Differences],
  },
  "5.1.5": {
    generated: [generatedDifferences],
    luarocks: [sampleDifferences],
    official: [officialLua515Differences],
  },
  "5.2.4": {
    generated: [generatedLua524Differences],
    luarocks: [sampleLua524Differences],
    official: [officialLua524Differences],
  },
  "5.3.6": {
    generated: [generatedLua536Differences],
    luarocks: [sampleLua536Differences],
    official: [officialLua536Differences],
  },
  "5.4.9": {
    generated: [generatedLua549Differences],
    luarocks: [sampleLua549Differences],
    official: [officialLua549Differences],
  },
  "5.5.1": {
    generated: [generatedLua551Differences],
    luarocks: [sampleLua551Differences],
    official: [officialLua551Differences],
  },
} satisfies Record<LuaVersion, Record<SourceCorpus, DifferenceGroup[][]>>;

type Differences = {
  prototypes: string[];
  counts: DifferenceCounts;
};

type Suite =
  | { name: "luarocks"; rocks: ReturnType<typeof loadSamples> }
  | { name: "official" }
  | { name: "generated"; seed?: number };
type SourceCorpus = Suite["name"];
type Check = "roundtrip" | "solve" | "readable";
type DifferenceGroup = Differences & { samples: string[]; solved?: Differences };
type RoundtripInput = {
  chunks: string;
  expected?: Map<string, Differences>;
  common?: Set<string>;
  checkExamples?: boolean;
};

const exact: Differences = {
  prototypes: [],
  counts: { signature: 0, instructions: 0, constants: 0, child_count: 0 },
};

function readBaseline(groups: DifferenceGroup[], solve: boolean) {
  const baseline = new Map<string, Differences>();
  for (const { samples, prototypes, counts, solved } of groups) {
    for (const path of samples) {
      if (baseline.has(path)) throw new Error(`Duplicate baseline entry ${path}`);
      baseline.set(path, solve && solved ? solved : { prototypes, counts });
    }
  }
  return baseline;
}

function sampleBaseline(corpus: SourceCorpus, version: LuaVersion, solve: boolean) {
  // A patch release can override specific cases from a shared baseline.
  const baseline = new Map<string, Differences>();
  for (const layer of baselines[version][corpus]) {
    for (const [path, differences] of readBaseline(layer, solve)) baseline.set(path, differences);
  }
  return baseline;
}

async function compileSamples(
  scratch: string, compiler: string, version: LuaVersion, suite: Suite, check: Check,
) {
  const chunks = join(scratch, "chunks");
  let samples: Map<string, string>;
  const directories = new Set<string>();
  async function prepareParent(file: string) {
    const directory = dirname(file);
    if (directories.has(directory)) return;
    await mkdir(directory, { recursive: true });
    directories.add(directory);
  }

  if (suite.name === "official") {
    const tests = officialSuites[version];
    samples = await officialSamples(tests, join(working, "official"), scratch);
    console.log(`Lua ${version} checks ${samples.size} sources from ${tests.name}.tar.gz.`);
  } else if (suite.name === "generated") {
    samples = new Map();
    const { seed } = suite;
    const programs = seed === undefined ? generatedSamples() : assignmentSamples(seed);
    for (const { path, source } of programs) {
      if (samples.has(path)) throw new Error(`Duplicate corpus sample ${path}`);
      const file = join(scratch, "sources", path);
      await prepareParent(file);
      await Bun.write(file, source);
      samples.set(path, file);
    }
  } else {
    samples = samplesFor(suite.rocks, version, compiler);
    console.log(`Lua ${version} accepts ${samples.size} of ${suite.rocks.size} distinct LuaRocks sources.`);
  }
  if (!samples.size) throw new Error("No Lua samples found in the selected corpus");

  // Readable mode checks structure and recompilation separately. Seeded
  // programs have no exceptions in either exact mode.
  const baseline = check === "readable" || (suite.name === "generated" && suite.seed !== undefined)
    ? new Map<string, Differences>() : sampleBaseline(suite.name, version, check === "solve");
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
  const common = suite.name === "luarocks"
    ? new Set([...suite.rocks].filter(([, releases]) => releases.length === versions.length).map(([path]) => path))
    : undefined;
  return { chunks, expected, common, checkExamples: suite.name === "generated" && suite.seed === undefined };
}

function readReport(rows: Report) {
  const reports = new Map<string, Differences>();
  for (const [path, row] of rows) {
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
  compiler: { program: string; release?: LuaVersion; interpreter?: string } | undefined,
  prepare: (scratch: string) => RoundtripInput | Promise<RoundtripInput>,
  check: Check,
) {
  await mkdir(working, { recursive: true });
  const scratch = await mkdtemp(join(working, "run-"));
  const output = join(working, report);
  try {
    const { chunks, expected, common, checkExamples } = await prepare(scratch);
    const recovered = join(scratch, "recompiled");
    const child = Bun.spawn([
      "cargo", "run", "--quiet", "--locked", "--release", "--",
      "--roundtrip", check === "readable" ? "-O3" : "--roundtrip-details",
      ...(check === "solve" ? ["--solve"] : []),
      ...(compiler?.interpreter ? ["--recompiled-dir", recovered] : []),
      ...(compiler ? ["--luac", compiler.program] : []),
      ...(compiler?.release ? ["--lua-version", compiler.release] : []),
      chunks,
    ], { cwd: project, stdout: "pipe", stderr: "pipe" });
    const [text, diagnostics, exit] = await Promise.all([
      new Response(child.stdout).text(), new Response(child.stderr).text(), child.exited,
    ]);
    const staged = join(scratch, "report.jsonl");
    await Bun.write(staged, text);
    await rename(staged, output);
    console.log(`Report ${output}`);
    if (exit !== 0) throw new Error(`Round-trip command exited with status ${exit}\n${diagnostics.trim()}`);

    const rows = readRoundtripRows(text);
    if (check === "readable") {
      checkReadable(rows, expected?.keys());
      if (checkExamples) checkReadableExamples(rows, compiler?.release);
      const stats = summarizeReadability(rows);
      if (!stats || stats.chunks !== rows.size) throw new Error("Missing -O3 readability statistics");
      if (compiler?.release) {
        const summary = summarizeSources(rows);
        if (!summary) throw new Error("Expected both debug and stripped chunks for each source");
        const runtime = compiler.interpreter;
        if (runtime) {
          const exercise = join(import.meta.dir, "generated/exercise.lua");
          const run = Bun.spawnSync([runtime, exercise, chunks, recovered], {
            stdin: Buffer.from([...rows.keys()].join("\n") + "\n"),
          });
          if (!run.success || Number(run.stdout.toString()) !== rows.size) {
            throw new Error(`Lua ${compiler.release} behavior check failed\n${run.stderr.toString()}`);
          }
        }
        console.log(`Lua ${compiler.release}  ${summary.total} sources structured and recompiled in both builds.`
          + (runtime ? " Runtime traces matched." : ""));
      } else {
        console.log(`${rows.size} chunks structured and recompiled.`);
      }
      console.log(`Across ${stats.chunks} chunks and ${stats.prototypes} prototypes, `
        + `${stats.layoutRequired} required layout preservation and ${stats.layoutRetries} retried it. `
        + `${stats.sourceLines} lines, ${stats.parallelAssignments}/${stats.assignments} parallel assignments, `
        + `${stats.branches} branch arms, ${stats.discardedTests} discarded tests.`);
      return;
    }
    const actual = readReport(rows);
    if (expected) checkRegression(actual, expected);
    if (compiler?.release) {
      const summary = summarizeSources(rows);
      if (!summary) throw new Error("Expected both debug and stripped chunks for each source");
      console.log(`Lua ${compiler.release}  ${summary.score} exact sources, baseline passed.`);
      if (common?.size && common.size !== summary.total) {
        const shared = summarizeSources(rows, common);
        if (!shared) throw new Error("Missing sources from the common set");
        console.log(`Lua ${compiler.release}  ${shared.score} on sources accepted by every compiler.`);
      }
    } else {
      const identical = [...actual.values()].filter(({ prototypes }) => prototypes.length === 0).length;
      console.log(`${identical}/${actual.size} exact chunks${expected ? ", baseline passed" : ""}.`);
    }
  } finally {
    await rm(scratch, { recursive: true, force: true });
  }
}

async function runFixtures() {
  const child = Bun.spawn([
    "cargo", "test", "--quiet", "--locked", "--test", "roundtrip", "--test", "readable", "--", "--nocapture",
  ], { cwd: project, stdout: "inherit", stderr: "inherit" });
  const exit = await child.exited;
  if (exit !== 0) throw new Error(`Fixture tests exited with status ${exit}`);
}

const usage = `bun tests/corpus/run.ts <luarocks|official|generated|all> [--lua-version ${versions.join("|")}|all] [--luac PROGRAM] [--solve|--readable] [--lua PROGRAM]
bun tests/corpus/run.ts generated --seed UINT32 [--lua-version ${versions.join("|")}|all] [--luac PROGRAM] [--solve|--readable] [--lua PROGRAM]
bun tests/corpus/run.ts fixtures
bun tests/corpus/run.ts bytecode PATH [--luac PROGRAM] [--baseline REPORT.jsonl] [--solve|--readable]

luarocks, official and all use every configured compiler by default. generated alone defaults to Lua 5.1.5.
official downloads pinned Lua test suites on first use and caches them in target/corpus/official/.
--luac selects one compiler. Each source must pass with and without debug information.
--readable requires structured, recompilable -O3 output. Only generated programs are also executed.
--lua selects a matching interpreter for a single release of the generated --readable check.`;

async function main() {
  const { positionals, values } = parseArgs({ allowPositionals: true, options: {
    chunks: { type: "string" },
    luac: { type: "string" },
    lua: { type: "string" },
    "lua-version": { type: "string" },
    seed: { type: "string" },
    solve: { type: "boolean" },
    readable: { type: "boolean" },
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
  if (values.readable && (values.solve || values.baseline)) {
    throw new Error("--readable cannot be combined with --solve or --baseline");
  }
  const check: Check = values.readable ? "readable" : values.solve ? "solve" : "roundtrip";
  const exercise = check === "readable" && (corpus === "generated" || corpus === "all");
  if (values.lua !== undefined && (!exercise || !values.lua)) {
    throw new Error("--lua requires a program and generated or all --readable");
  }
  const suffix = check === "readable" ? "-readable" : check === "solve" ? "-solved" : "";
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
    const report = `external${values.baseline ? "-current" : ""}${suffix}.jsonl`;
    if (values.baseline && resolve(values.baseline) === join(working, report)) {
      throw new Error("Move the baseline report to a separate path before comparing");
    }
    const expected = values.baseline ? readReport(readRoundtripRows(await Bun.file(values.baseline).text())) : undefined;
    const selected = compiler ? { program: compiler } : undefined;
    await runRoundtrip(report, selected, () => ({ chunks: resolve(path), expected }), check);
    return;
  }
  if (values.baseline !== undefined || values.chunks !== undefined) {
    throw new Error("--baseline and --chunks require a bytecode run");
  }
  if (corpus === "fixtures") {
    if (compiler !== undefined || requestedVersion !== undefined || check !== "roundtrip") {
      throw new Error("The fixtures corpus uses the bundled Lua 5.1.5 compiler");
    }
    await runFixtures();
    return;
  }
  if (corpus !== "luarocks" && corpus !== "official" && corpus !== "generated" && corpus !== "all") {
    throw new Error(usage);
  }

  const requested = requestedVersion ?? (corpus === "generated" && !compiler ? legacyVersion : undefined);
  const selected = selectCompilers(requested, compiler);
  if (values.lua && selected.length !== 1) throw new Error("Select a single Lua version when using --lua");
  const targets = selected.map(({ version, path }) => ({
    version, path, interpreter: exercise ? selectInterpreter(version, path, values.lua) : undefined,
  }));
  const suites: Suite[] = [];
  if (corpus === "official" || corpus === "all") suites.push({ name: "official" });
  if (corpus === "luarocks" || corpus === "all") suites.push({ name: "luarocks", rocks: loadSamples() });
  if (corpus === "generated" || corpus === "all") suites.push({ name: "generated", seed });
  for (const { version, path: sourceCompiler, interpreter } of targets) {
    for (const input of suites) {
      const suite = seed === undefined ? input.name : `assignments-${seed}`;
      console.log(`Running ${suite} corpus with Lua ${version}`);
      const reportName = version === legacyVersion && input.name !== "official" ? suite : `${suite}-${version}`;
      await runRoundtrip(
        `${reportName}${suffix}.jsonl`,
        { program: sourceCompiler, release: version, interpreter: input.name === "generated" ? interpreter : undefined },
        (scratch) => compileSamples(scratch, sourceCompiler, version, input, check),
        check,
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
