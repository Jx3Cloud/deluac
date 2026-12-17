import type { Report } from "../../../tools/roundtrip-report";
import type { LuaVersion } from "../compilers";

// Count the assignment defining Run in each chunk. Each example sets a
// ceiling only on the structure it exercises. The VM checks the results,
// arity, calls and mutations independently.
type Example = {
  body: string;
  assignments?: number;
  branches?: number;
  parallel?: boolean;
  discarded?: number;
  // Exactly one result must survive until the next lookup on these VMs.
  keepResult?: LuaVersion | "all";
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
    branches: 1, keepResult: "all",
  },
  "boolean-result": {
    body: "if probe(row) then return false else return true end",
  },
  "blank-alternatives": {
    body: "if active then elseif probe(row) == nil then elseif row.ready then emit(row) end",
    branches: 1,
  },
  "shared-open-exit": {
    body: "if active then return nil, emit(row) end\nif probe(row) then return nil, emit(row) end\nreturn true",
    branches: 1,
  },
  "unreachable-call": {
    body: "if probe(row) and false then emit(9) end\nif false then return 1 end\nreturn row.initial",
    // Lua 5.1.2 jumps over the arm without writing false to the slot.
    keepResult: "5.1.2",
  },
  "exclusive-calls": {
    body: "if active then emit(row) elseif probe(row) then emit(row) end",
    branches: 1,
  },
  "separate-calls": {
    body: "if active then emit(row) end\nif probe(row) then emit(row) end",
    branches: 2,
  },
  "exclusive-stores": {
    body: "if active then row.left = 2 elseif probe(row) then row.left = 2 end",
    branches: 1, assignments: 2,
  },
  "fallthrough": {
    body: "if active then emit(1) elseif probe(row) then return 3 else emit(2) end\nemit(3)",
    branches: 2,
  },
  "boolean-bypass": {
    body: "if row.initial == nil then return false else return row.ready end",
  },
  "strict-true": {
    body: "if row.initial then return true end\nreturn emit(row)",
    branches: 1,
  },
  "single-result": {
    body: "if active then return false end\nreturn (probe(row))",
  },
  "open-result": {
    body: "if active then return false end\nreturn probe(row)",
    branches: 1,
  },
  "late-capture": {
    body: "probe(row)\nlocal value\nvalue = row.initial\nlocal function read() return value end\nemit(read())\nreturn read()",
    assignments: 3,
  },
  "return-binding": {
    body: "local value = row.initial\nif value ~= nil then return value end\nreturn nil",
  },
  "identical-actions": {
    body: "if probe(row) then emit(7) else emit(7) end",
  },
  "assigned-call": {
    body: "local x\nif active then x = probe(row) else x = row.initial end\nreturn x",
    assignments: 1, branches: 1,
  },
  "assigned-or-returned": {
    body: "local x\nif active then return probe(row) elseif row.ready then x = emit(row) else x = row.initial end\nreturn x",
    assignments: 1, branches: 2,
  },
  "assigned-default": {
    body: "local x = 42\nif active then x = probe(row) end\nreturn x",
    assignments: 1, branches: 1,
  },
  "assigned-nil": {
    body: "local x\nif probe(row) then x = emit(row) end\nreturn x",
    assignments: 1, branches: 1,
  },
  "assigned-local": {
    body: "local x\nif active then x = active else x = row.initial end\nreturn x",
    assignments: 1,
  },
  "observed-default": {
    body: "local x = probe(row)\nif active then x = emit(row) end\nreturn x",
    branches: 1,
  },
  "assigned-capture": {
    body: "local x\nlocal function read() return x end\nif active then x = probe(row) else x = 3 end\nreturn x, read()",
    branches: 1,
  },
  "exiting-arms": {
    body: "local x = probe(row)\nif x ~= nil then return x else return nil end\nemit(9)",
    assignments: 1,
  },
  "nested-fallthrough": {
    body: "if active then\n  if row.ready then return 1 end\nelse\n  return 2\nend\nreturn emit(row)",
    branches: 2,
  },
  "break-or-return": {
    body: "for i = 1, 2 do\n  if active then break elseif row.ready then return false else return nil end\n  emit(i)\nend\nreturn 1",
    branches: 2,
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
  "entry-break": {
    body: "local i = 0\nwhile i < 3 do\n  if not probe(i) then break end\n  emit(i)\n  i = i + 1\nend\nreturn i",
  },
  "entry-break-chain": {
    body: "local i = 0\nwhile true do\n  if i >= 3 then break end\n  if probe(i) then break end\n  emit(i)\n  i = i + 1\nend\nreturn i",
  },
  "entry-alternative": {
    body: "local i = 0\nwhile true do\n  if probe(i) and i < 3 then\n    local x = emit(i)\n    i = i + 1\n    emit(x)\n  else\n    break\n  end\nend\nreturn i",
  },
  "entry-binding": {
    body: "local i = 0\nwhile i < 3 do\n  local x = probe(i)\n  if not x then break end\n  emit(x)\n  i = i + 1\nend\nreturn i",
    branches: 1,
  },
  "unreachable-loop": {
    keepResult: "5.1.2",
    body: "while probe(active) and false do emit(row) end\nreturn row.initial",
  },
  "method-results": {
    body: "local t = {value = row.initial}\nfunction t.call(self, key, ...) return self.value, key, ... end\nreturn t.call(t, active, probe(row))",
  },
  "receiver-argument": {
    body: "local t = row\nlocal function swap() t = row.owner return probe(t) end\nreturn t.emit(t, swap(), t)",
  },
  "receiver-capture": {
    body: "local t = {n = row.left}\nfunction t:get() return function() return self.n end end\nlocal read = t:get()\nt.n = probe(row)\nreturn read()",
  },
  "numeric-choice": {
    body: "local rank\nif active then rank = 0 else rank = 1 end\nemit(rank)\nreturn rank",
    assignments: 2,
  },
  "string-choice": {
    body: 'if probe(active) then return "" end\nreturn "no"',
    assignments: 1,
  },
  "choice-subtype": {
    body: "if active then return 1 else return 1.0 end",
  },
  "choice-capture": {
    body: 'local value\nif probe(row) then value = "active" else value = "inactive" end\nreturn function() return value end',
    assignments: 2,
  },
  "nullable-choice": {
    body: 'local value\nif active then value = row.initial else value = "other" end\nemit(value)\nreturn value',
    branches: 1,
  },
  "strict-choice": {
    body: "local value\nif active then value = not not probe(row) else value = false end\nemit(value)\nreturn value",
    assignments: 2,
  },
  "assigned-identity": {
    body: "local x = row.initial\nlocal result\nif x == false then result = false else result = x end\nemit(result)\nreturn result",
  },
  "equal-local-stores": {
    body: "local x\nif probe(row) then x = 7 else x = 7 end\nemit(x)\nreturn x",
    assignments: 2,
  },
  "observed-choice": {
    body: "local x\nif row.missing then x = 7 else x = 7 end\nemit(x)\nreturn x",
    assignments: 2, discarded: 1,
  },
  "open-fallback": {
    body: "if active then return 1 end\nreturn emit(row)",
    branches: 1,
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

export function checkReadableExamples(rows: Report, version?: LuaVersion) {
  for (const { path, example } of readableSamples()) {
    for (const build of ["debug", "stripped"]) {
      const chunk = `${build}/${path}c`;
      const stats = rows.get(chunk)?.readability;
      const keepResult = example.keepResult === "all" ||
        (version !== undefined && example.keepResult === version);
      if (!stats || stats.layout_retries.length || stats.layout_required.length ||
          stats.branches > (example.branches ?? 0) ||
          (keepResult ? stats.discarded_tests !== 1 : stats.discarded_tests > (example.discarded ?? 0)) ||
          (example.assignments !== undefined && stats.assignments > example.assignments) ||
          (example.parallel && !stats.parallel_assignments)) {
        throw new Error(`Unexpected readable structure for ${chunk}: ${JSON.stringify(stats)}`);
      }
    }
  }
}
