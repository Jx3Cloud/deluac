---@mod java-tools.tools.mapstruct.names how close two property names are
---
---@brief [[
---Ranks names by how likely one is a misspelling or a near relative of another, so a
---fix can offer the property the user meant first.
---@brief ]]

local M = {}

---Edit distance between two names, ignoring case.
---@param a string
---@param b string
---@return integer
local function distance(a, b)
  a, b = a:lower(), b:lower()

  local prev = {}

  for j = 0, #b do
    prev[j] = j
  end

  for i = 1, #a do
    local cur = { [0] = i }

    for j = 1, #b do
      local cost = a:byte(i) == b:byte(j) and 0 or 1
      cur[j] = math.min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + cost)
    end

    prev = cur
  end

  return prev[#b]
end

---How far `name` is from `other`: lower is closer. A name that contains the other, like
---`customerName` and `name`, counts as near.
---@param name string
---@param other string
---@return number
local function score(name, other)
  local a, b = name:lower(), other:lower()

  if a:find(b, 1, true) or b:find(a, 1, true) then
    return math.abs(#a - #b) / 2
  end

  return distance(a, b)
end

---The candidates, closest to `name` first. Ties keep their order.
---@generic T
---@param name string
---@param candidates T[]
---@param key? fun(candidate: T): string
---@return T[]
function M.rank(name, candidates, key)
  key = key or function(c)
    return c
  end

  local scored = {}

  for i, c in ipairs(candidates) do
    scored[i] = { value = c, score = score(name, key(c)), order = i }
  end

  table.sort(scored, function(x, y)
    if x.score ~= y.score then
      return x.score < y.score
    end

    return x.order < y.order
  end)

  return vim.tbl_map(function(s)
    return s.value
  end, scored)
end

---The candidate a misspelled `name` most likely meant, or nil when none is close enough
---to guess.
---@param name string
---@param candidates string[]
---@return string|nil
function M.closest(name, candidates)
  local best = M.rank(name, candidates)[1]

  if best and score(name, best) <= math.max(1, math.floor(#name / 3)) then
    return best
  end
end

return M
