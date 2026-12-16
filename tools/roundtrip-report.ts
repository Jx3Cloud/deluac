export const differenceKinds = ["signature", "instructions", "constants", "child_count"] as const;
export type DifferenceCounts = Record<(typeof differenceKinds)[number], number>;

const structureCounts = [
  "prototypes", "assignments", "parallel_assignments", "branches", "discarded_tests", "source_lines",
] as const;
type Readability = Record<(typeof structureCounts)[number], number> & {
  layout_required: number[];
  layout_retries: number[];
};

type RoundtripRow = {
  path: string;
  status: "identical" | "different" | "different_number_model" | "error";
  binary_identical?: boolean;
  differences?: DifferenceCounts;
  prototype_differences?: { prototype: string }[];
  block_prototypes?: number[];
  readability?: Readability;
  ir?: { indexed_match: boolean; resolved_match: boolean };
  solver?: { attempts: number; solved: boolean };
};

export type Report = Map<string, RoundtripRow>;

const statuses = new Set(["identical", "different", "different_number_model", "error"]);

function prototypeIds(ids: number[], count = Number.MAX_SAFE_INTEGER) {
  return Array.isArray(ids) && ids.every(id => Number.isSafeInteger(id) && id >= 0 && id < count)
    && new Set(ids).size === ids.length;
}

export function readRoundtripRows(text: string): Report {
  const rows: Report = new Map();
  for (const line of text.split("\n")) {
    if (!line.trim()) continue;
    const row = JSON.parse(line) as RoundtripRow | null;
    if (typeof row?.path !== "string" || !row.path) throw new Error("Missing chunk path in report");
    const path = process.platform === "win32" ? row.path.replaceAll("\\", "/") : row.path;
    if (rows.has(path)) throw new Error(`Duplicate report path ${path}`);
    if (!statuses.has(row.status) || (row.status !== "error" && typeof row.binary_identical !== "boolean")) {
      throw new Error(`Invalid round-trip result for ${path}`);
    }
    if (row.ir !== undefined &&
        (typeof row.ir?.indexed_match !== "boolean" || typeof row.ir?.resolved_match !== "boolean")) {
      throw new Error(`Invalid IR result for ${path}`);
    }
    if (row.block_prototypes !== undefined && !prototypeIds(row.block_prototypes, row.readability?.prototypes)) {
      throw new Error(`Invalid block prototype IDs for ${path}`);
    }
    const stats = row.readability;
    if (stats !== undefined && (!stats || !row.block_prototypes ||
        !structureCounts.every(key => Number.isSafeInteger(stats[key]) && stats[key] >= 0)
        || stats.prototypes < 1 || stats.parallel_assignments > stats.assignments
        || !prototypeIds(stats.layout_retries, stats.prototypes)
        || !prototypeIds(stats.layout_required, stats.prototypes)
        || stats.layout_retries.some(id => stats.layout_required.includes(id)))) {
      throw new Error(`Invalid readability statistics for ${path}`);
    }
    if (row.solver !== undefined &&
        (typeof row.solver?.solved !== "boolean" || !Number.isInteger(row.solver.attempts) ||
          row.solver.attempts < 0 || (row.solver.solved && (row.status !== "identical" || !row.solver.attempts)))) {
      throw new Error(`Invalid solver result for ${path}`);
    }
    if (row.prototype_differences !== undefined &&
        (!Array.isArray(row.prototype_differences) ||
          row.prototype_differences.some((entry) => typeof entry?.prototype !== "string"))) {
      throw new Error(`Invalid prototype differences for ${path}`);
    }
    rows.set(path, row);
  }
  if (!rows.size) throw new Error("No Lua chunks found in the corpus report");
  return rows;
}

// Readable output can have different instructions. Require a successful
// recompile and structured statements for every function in every chunk.
export function checkReadable(rows: Report, expected?: Iterable<string>) {
  if (expected) {
    const missing = new Set(expected);
    for (const path of rows.keys()) {
      if (!missing.delete(path)) throw new Error(`Unexpected chunk ${path}`);
    }
    if (missing.size) throw new Error(`Missing chunk ${missing.values().next().value}`);
  }
  const failures = [];
  for (const [path, row] of rows) {
    if (!row.binary_identical || (row.status !== "identical" && row.status !== "different")) {
      failures.push(`${path}: incompatible round trip (${row.status})`);
    } else if (!row.block_prototypes) {
      throw new Error(`${path}: expected a report from -O3 --roundtrip`);
    } else if (row.block_prototypes.length) {
      failures.push(`${path}: block interpreter in prototypes ${row.block_prototypes.join(", ")}`);
    }
  }
  if (failures.length) throw new Error(failures.join("\n"));
}

// These are raw counts across the compiled chunks, including both builds
// when present. Source coverage is still measured once per source pair.
export function summarizeReadability(rows: Report) {
  const totals = {
    chunks: 0, prototypes: 0, layoutRequired: 0, layoutRetries: 0, blockPrototypes: 0,
    sourceLines: 0, assignments: 0, parallelAssignments: 0, branches: 0, discardedTests: 0,
  };
  for (const row of rows.values()) {
    const stats = row.readability;
    if (!stats) continue;
    totals.chunks++;
    totals.prototypes += stats.prototypes;
    totals.layoutRequired += stats.layout_required.length;
    totals.layoutRetries += stats.layout_retries.length;
    totals.blockPrototypes += row.block_prototypes!.length;
    totals.sourceLines += stats.source_lines;
    totals.assignments += stats.assignments;
    totals.parallelAssignments += stats.parallel_assignments;
    totals.branches += stats.branches;
    totals.discardedTests += stats.discarded_tests;
  }
  return totals.chunks ? totals : undefined;
}

// Only source suites have paired paths. An arbitrary bytecode tree may contain
// either kind of chunk, so leave it ungrouped unless every pair is present.
export function summarizeSources(report: Report, subset?: ReadonlySet<string>) {
  let pairs = 0;
  let total = 0;
  let exact = 0;
  let additional = 0;
  for (const [path, debug] of report) {
    if (!path.startsWith("debug/")) continue;
    const name = path.slice("debug/".length);
    const stripped = report.get(`stripped/${name}`);
    if (!stripped || !name.endsWith(".luac")) return;
    pairs++;
    if (subset && !subset.has(name.slice(0, -1))) continue;
    total++;
    if (debug.status !== "identical" || stripped.status !== "identical") continue;
    if (debug.solver?.solved || stripped.solver?.solved) additional++;
    else exact++;
  }
  if (!total || pairs * 2 !== report.size || (subset && total !== subset.size)) return;
  const score = `${exact}${additional ? `(+${additional})` : ""}/${total}`;
  return { total, exact, additional, score };
}

function summarize(report: Report) {
  const statusCounts = { identical: 0, different: 0, different_number_model: 0, error: 0 };
  let identicalSerialization = 0;
  let differentSerialization = 0;
  const ir = { compared: 0, indexedMatches: 0, resolvedMatches: 0, differentBytecodeWithResolvedMatch: 0 };
  for (const row of report.values()) {
    statusCounts[row.status]++;
    if (row.binary_identical === true) identicalSerialization++;
    if (row.binary_identical === false) differentSerialization++;
    if (row.ir) {
      ir.compared++;
      ir.indexedMatches += Number(row.ir.indexed_match);
      ir.resolvedMatches += Number(row.ir.resolved_match);
      ir.differentBytecodeWithResolvedMatch += Number(row.status === "different" && row.ir.resolved_match);
    }
  }
  return {
    sources: summarizeSources(report),
    chunks: report.size,
    statuses: statusCounts,
    identicalSerialization,
    differentSerialization,
    readability: summarizeReadability(report),
    ir: ir.compared ? ir : undefined,
  };
}

function matchChanges(before: Report, after: Report, match: (row: RoundtripRow) => boolean | undefined) {
  const gained = [];
  const lost = [];
  let compared = 0;
  for (const [path, row] of before) {
    const prior = match(row);
    const current = match(after.get(path)!);
    if (prior === undefined || current === undefined) continue;
    compared++;
    if (!prior && current) gained.push(path);
    if (prior && !current) lost.push(path);
  }
  return compared ? { compared, gained, lost } : undefined;
}

function compare(before: Report, after: Report) {
  const missing = [...before.keys()].filter((path) => !after.has(path));
  const added = [...after.keys()].filter((path) => !before.has(path));
  if (missing.length || added.length) {
    throw new Error(`Reports cover different chunks (${missing.length} missing, ${added.length} added)`);
  }
  const newlyDifferingPrototypes = [];
  for (const [path, row] of after) {
    const previous = before.get(path)?.prototype_differences;
    if (!previous || !row.prototype_differences) continue;
    const known = new Set(previous.map(({ prototype }) => prototype));
    const prototypes = row.prototype_differences
      .map(({ prototype }) => prototype)
      .filter((prototype) => !known.has(prototype));
    if (prototypes.length) newlyDifferingPrototypes.push({ path, prototypes });
  }
  return {
    before: summarize(before),
    after: summarize(after),
    exactBytecode: matchChanges(before, after, (row) => row.status === "identical"),
    binarySerialization: matchChanges(before, after, (row) => row.binary_identical),
    successfulRoundtrip: matchChanges(before, after, (row) => row.status === "identical" || row.status === "different"),
    structured: matchChanges(before, after, row => row.block_prototypes && row.block_prototypes.length === 0),
    withoutLayoutRetry: matchChanges(before, after, row => row.readability && row.readability.layout_retries.length === 0),
    indexedIr: matchChanges(before, after, (row) => row.ir?.indexed_match),
    resolvedIr: matchChanges(before, after, (row) => row.ir?.resolved_match),
    newlyDifferingPrototypes,
  };
}

if (import.meta.main) {
  const usage = "bun tools/roundtrip-report.ts REPORT.jsonl [AFTER.jsonl]";
  try {
    const args = Bun.argv.slice(2);
    if (args[0] === "--help" || args[0] === "-h") {
      console.log(usage);
    } else {
      const [beforePath, afterPath] = args;
      if (!beforePath || args.length > 2) throw new Error(usage);
      const before = readRoundtripRows(await Bun.file(beforePath).text());
      const result = afterPath
        ? compare(before, readRoundtripRows(await Bun.file(afterPath).text()))
        : summarize(before);
      console.log(JSON.stringify(result, null, 2));
    }
  } catch (error) {
    console.error((error as Error).message);
    process.exitCode = 1;
  }
}
