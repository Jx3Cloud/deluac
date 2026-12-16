import type { Report } from "../../../tools/roundtrip-report";

// Count the assignment defining Run in each chunk. Each example sets a
// ceiling only on the structure it exercises. The VM checks the results,
// arity, calls and mutations independently.
type Example = {
  body: string;
  assignments?: number;
  branches?: number;
  parallel?: boolean;
  discarded?: number;
};

const examples: Record<string, Example> = {
  "equal-returns": {
    body: "if active then return true else return true end",
  },
  "equal-open-returns": {
    body: "if probe(active) then return nil, emit(row) end\nreturn nil, emit(row)",
  },
  "implicit-return": {
    body: "if probe(active) == false then return end",
  },
  "observed-lookup": {
    body: "if row.missing then return 1 else return 1 end",
    discarded: 1,
  },
  "conditional-call": {
    body: "if active and probe(row) then end\nreturn row.initial",
    branches: 1,
  },
  "boolean-result": {
    body: "if probe(row) then return false else return true end",
  },
  "merged-clears": {
    body: "probe(row)\nlocal a, b\na = 1\nb = 2\nemit(a, b)\nreturn a, b",
    assignments: 3,
  },
  "entry-pair": {
    body: "local a, b\na, b = active, row.initial\nemit(a, b)\nreturn a, b",
    assignments: 2, parallel: true,
  },
  "staged-stores": {
    body: "row.left, row.right, row.last = probe(active), row.ready or active, emit(row)",
    assignments: 2, parallel: true,
  },
  "private-fields": {
    body: "local t = {}\nt.row = row\nt.ready = active\nreturn t",
    assignments: 1,
  },
  "shared-loop-header": {
    body: `local i = 2
while true do
  local n = i
  if n == 0 then return end
  i = i - 1
  if active then emit(n) end
end`,
    branches: 2,
  },
};

export function* readableSamples() {
  for (const [name, example] of Object.entries(examples)) {
    const body = example.body.replaceAll("\n", "\n  ");
    yield {
      path: `generated/readable/${name}.lua`,
      source: `function Run(row, active, probe, emit)\n  ${body}\nend\n`,
      example,
    };
  }
}

export function checkReadableExamples(rows: Report) {
  for (const { path, example } of readableSamples()) {
    for (const build of ["debug", "stripped"]) {
      const chunk = `${build}/${path}c`;
      const stats = rows.get(chunk)?.readability;
      if (!stats || stats.layout_retries.length || stats.layout_required.length ||
          stats.branches > (example.branches ?? 0) || stats.discarded_tests > (example.discarded ?? 0) ||
          (example.assignments !== undefined && stats.assignments > example.assignments) ||
          (example.parallel && !stats.parallel_assignments)) {
        throw new Error(`Unexpected readable structure for ${chunk}: ${JSON.stringify(stats)}`);
      }
    }
  }
}
