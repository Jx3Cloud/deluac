export interface Example {
  id: string;
  name: string;
  description: string;
  source: string;
  stripped?: boolean;
  header?: string;
}

export const examples: Example[] = [
  {
    id: "fibonacci",
    name: "Fibonacci",
    description: "Follow a recursive function and compare how each mode handles the last return.",
    source: `local function fibonacci(n)
  if n <= 1 then
    return n
  end
  local sum = fibonacci(n - 1) + fibonacci(n - 2)
  return sum
end

print("Fibonacci:", fibonacci(10))
`,
  },
  {
    id: "counter",
    name: "Closure counter",
    description: "See how an inner function captures and updates a local variable.",
    source: `local function counter(start)
  local value = start
  return function(step)
    value = value + (step or 1)
    return value
  end
end

local nextCount = counter(0)
print(nextCount(), nextCount(4))
`,
  },
  {
    id: "scores",
    name: "High scores",
    description: "Trace a loop that filters a table and builds a list of players.",
    source: `local scores = {64, 95, 87, 100}
local winners = {}
for player, score in ipairs(scores) do
  if score >= 90 then
    winners[#winners + 1] = "Player " .. player
  end
end

return table.concat(winners, ", ")
`,
  },
  {
    id: "pointer",
    name: "Stripped names",
    description: "Use a Lua declaration to recover names for two results without debug info.",
    stripped: true,
    header: `---@return number x
---@return number y
function pointer.position() end`,
    source: `local function distance()
  local x, y = pointer.position()
  return math.sqrt(x * x + y * y)
end

return distance()
`,
  },
];
