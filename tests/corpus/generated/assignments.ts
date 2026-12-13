import type { GeneratedSample } from "./cases";

// Keep the sequence independent of the compiler, platform and Math.random.
// The upper bits of this 32-bit linear congruential generator choose each
// grammar production. Resample duplicates to keep 1,500 distinct sources.
export function* assignmentSamples(seed: number): Generator<GeneratedSample> {
  let state = seed;
  function index(length: number) {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return (state >>> 7) % length;
  }
  const choose = (values: string[]) => values[index(values.length)]!;
  const seen = new Set<string>();
  while (seen.size < 1500) {
    const width = 2 + index(10);
    const position = index(width);
    const targets = Array.from({ length: width }, (_, i) => `dst.k${i}`);
    targets[position] = choose([
      `dst.k${position}`, "dst[key]", "dst[box.slot]", `box.out.k${position}`, "value", "memo",
    ]);
    const values = Array.from({ length: width }, (_, i) => choose([
      `box.f${i} or key`, `box.f${i} and value`, `box.f${i} and false or value`,
      `key or box.f${i}`, "box[k] or key", `box.f${i}`, `key + ${i}`, "read(value, k)",
      `not box.f${i}`, "value", "nil", "box:resolve(key, k) or key",
    ]));
    // Exercise both missing values and expressions that can fill more
    // than one slot. A register or constant can also be stored directly.
    switch (choose(["full", "pad", "call", "varargs", "constant"])) {
      case "pad": values.pop(); break;
      case "call": values.splice(-2, 2, "read(key)"); break;
      case "varargs": values.splice(-2, 2, "..."); break;
      case "constant": values[width - 1] = "17"; break;
    }
    const assignment = `${targets.join(", ")} = ${values.join(", ")}`;
    const body = choose([
      assignment,
      `do local tmp = box.tmp read(tmp) end\n  ${assignment}`,
      `if value then ${assignment} end`,
      `${assignment}\n  read(box)\n  ${assignment}`,
      `local first = box.v\n  ${assignment}\n  read(first)`,
    ]);
    if (seen.has(body)) continue;
    seen.add(body);
    yield {
      path: `generated/assignments/${seed}/${seen.size}.lua`,
      source: `local memo = ...
return function(box, dst, key, value, read, k, ...)
  ${body}
end
`,
    };
  }
}
