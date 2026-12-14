---@mod java-tools.tools.spring.openapi.compare comparing two OpenAPI documents
---
---@brief [[
---Compares two specs, like the running app's and the one checked into the project.
---The report lists operations, parameters, bodies, response codes and schemas that
---differ. `plain` strips key order so both sides can be written out alike for a side
---by side diff.
---@brief ]]

local yaml = require('java-tools.tools.spring.openapi.yaml')

local M = {}

local VERBS =
  { get = true, put = true, post = true, delete = true, options = true, head = true, patch = true, trace = true }

---A copy without key-order metatables, so both sides sort the same way.
---@param v any
---@return any
function M.plain(v)
  if type(v) ~= 'table' then
    return v
  end

  local mt = getmetatable(v)
  local out = (mt and mt.__list) and yaml.list() or {}

  for k, x in pairs(v) do
    out[k] = M.plain(x)
  end

  return out
end

---@param doc table
---@return table<string, table> operations by `VERB /path`
local function operations(doc)
  local out = {}

  for path, item in pairs(type(doc.paths) == 'table' and doc.paths or {}) do
    for verb, op in pairs(type(item) == 'table' and item or {}) do
      if VERBS[verb] then
        out[verb:upper() .. ' ' .. path] = op
      end
    end
  end

  return out
end

---@param op table
---@return table<string, boolean> `in:name` of each parameter
local function parameter_set(op)
  local out = {}

  for _, p in ipairs(type(op.parameters) == 'table' and op.parameters or {}) do
    if type(p) == 'table' and p.name then
      out[(p['in'] or '?') .. ':' .. p.name] = true
    end
  end

  return out
end

---@param op table
---@return table<string, boolean>
local function response_set(op)
  local out = {}

  for code in pairs(type(op.responses) == 'table' and op.responses or {}) do
    out[tostring(code)] = true
  end

  return out
end

---Keys in `a` and not in `b`, sorted.
local function only_in(a, b)
  local out = {}

  for k in pairs(a) do
    if not b[k] then
      out[#out + 1] = k
    end
  end

  table.sort(out)

  return out
end

---@param ours table
---@param theirs table
---@param lines string[]
---@param names string[] what to call each side
local function compare_operations(ours, theirs, lines, names)
  local a, b = operations(ours), operations(theirs)

  for _, key in ipairs(only_in(a, b)) do
    lines[#lines + 1] = '+ ' .. key .. '   only in ' .. names[1]
  end

  for _, key in ipairs(only_in(b, a)) do
    lines[#lines + 1] = '- ' .. key .. '   only in ' .. names[2]
  end

  local common = {}

  for key in pairs(a) do
    if b[key] then
      common[#common + 1] = key
    end
  end

  table.sort(common)

  for _, key in ipairs(common) do
    local diffs = {}
    local pa, pb = parameter_set(a[key]), parameter_set(b[key])

    for _, p in ipairs(only_in(pa, pb)) do
      diffs[#diffs + 1] = '    + parameter ' .. p
    end

    for _, p in ipairs(only_in(pb, pa)) do
      diffs[#diffs + 1] = '    - parameter ' .. p
    end

    if (a[key].requestBody ~= nil) ~= (b[key].requestBody ~= nil) then
      diffs[#diffs + 1] = a[key].requestBody and '    + request body' or '    - request body'
    end

    local ra, rb = response_set(a[key]), response_set(b[key])

    for _, c in ipairs(only_in(ra, rb)) do
      diffs[#diffs + 1] = '    + response ' .. c
    end

    for _, c in ipairs(only_in(rb, ra)) do
      diffs[#diffs + 1] = '    - response ' .. c
    end

    if #diffs > 0 then
      lines[#lines + 1] = '~ ' .. key
      vim.list_extend(lines, diffs)
    end
  end
end

---@param doc table
---@return table<string, table>
local function schemas(doc)
  local c = type(doc.components) == 'table' and doc.components or {}
  return type(c.schemas) == 'table' and c.schemas or {}
end

---@param ours table
---@param theirs table
---@param lines string[]
---@param names string[]
local function compare_schemas(ours, theirs, lines, names)
  local a, b = schemas(ours), schemas(theirs)

  for _, name in ipairs(only_in(a, b)) do
    lines[#lines + 1] = '+ schema ' .. name .. '   only in ' .. names[1]
  end

  for _, name in ipairs(only_in(b, a)) do
    lines[#lines + 1] = '- schema ' .. name .. '   only in ' .. names[2]
  end

  local common = {}

  for name in pairs(a) do
    if b[name] then
      common[#common + 1] = name
    end
  end

  table.sort(common)

  for _, name in ipairs(common) do
    local pa = type(a[name].properties) == 'table' and a[name].properties or {}
    local pb = type(b[name].properties) == 'table' and b[name].properties or {}
    local plus, minus = only_in(pa, pb), only_in(pb, pa)

    if #plus > 0 or #minus > 0 then
      lines[#lines + 1] = '~ schema ' .. name

      for _, p in ipairs(plus) do
        lines[#lines + 1] = '    + property ' .. p
      end

      for _, p in ipairs(minus) do
        lines[#lines + 1] = '    - property ' .. p
      end
    end
  end
end

---A report of what differs, `+` for what only the first spec has, `-` for the second.
---@param ours table
---@param theirs table
---@param names? string[] what to call each side
---@return string[] lines, integer differences
function M.report(ours, theirs, names)
  names = names or { 'the first spec', 'the second spec' }
  local lines = {}
  compare_operations(ours, theirs, lines, names)
  compare_schemas(ours, theirs, lines, names)

  local count = #vim.tbl_filter(function(l)
    return l:match('^[+%-~] ') ~= nil
  end, lines)

  local na = vim.tbl_count(operations(ours))
  local nb = vim.tbl_count(operations(theirs))
  table.insert(lines, 1, ('Operations: %d in %s, %d in %s. %d differences.'):format(na, names[1], nb, names[2], count))
  table.insert(lines, 2, '')

  return lines, count
end

return M
