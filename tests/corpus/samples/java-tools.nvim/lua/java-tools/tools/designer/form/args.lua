---@mod java-tools.tools.designer.form.args annotation arguments
---
---@brief [[
---Rebuilds an annotation with some arguments changed and the rest kept as written.
---@brief ]]

local source = require('java-tools.tools.designer.source')

local M = {}

---Where known arguments go, so rebuilt annotations read the way people write them.
local ORDER = {
  'name',
  'mappedBy',
  'fetch',
  'cascade',
  'orphanRemoval',
  'optional',
  'nullable',
  'unique',
  'length',
  'precision',
  'scale',
  'columnDefinition',
  'insertable',
  'updatable',
}

---Source text of an argument value.
---@param v java-tools.java.Value
---@param text string The file the annotation comes from.
---@return string
function M.render_value(v, text)
  if v.kind == 'string' then
    local escaped = tostring(v.value):gsub('\\', '\\\\'):gsub('"', '\\"')
    return '"' .. escaped .. '"'
  end

  if v.kind == 'expr' then
    return tostring(v.value)
  end

  if v.kind == 'annotation' then
    return text:sub(v.value.s, v.value.e)
  end

  if v.kind == 'array' then
    local parts = {}

    for _, item in ipairs(v.value) do
      parts[#parts + 1] = M.render_value(item, text)
    end

    if #parts == 1 then
      return parts[1]
    end

    return '{' .. table.concat(parts, ', ') .. '}'
  end

  return ''
end

---Argument names in output order: known ones first, `value` before everything, others sorted.
---@param current table<string, string>
---@return string[]
local function ordered_keys(current)
  local keys, seen = {}, {}

  if current.value then
    keys[1] = 'value'
    seen.value = true
  end

  for _, k in ipairs(ORDER) do
    if current[k] ~= nil then
      keys[#keys + 1] = k
      seen[k] = true
    end
  end

  local rest = {}

  for k in pairs(current) do
    if not seen[k] then
      rest[#rest + 1] = k
    end
  end

  table.sort(rest)

  return vim.list_extend(keys, rest)
end

---Rebuilds an annotation. In `changes` a string sets an argument, `''` drops it, and an
---argument not named keeps its current value.
---@param ann java-tools.java.Annotation|nil
---@param name string
---@param changes table<string, string>
---@param text string The file the annotation comes from.
---@return string
function M.rebuild(ann, name, changes, text)
  local current = {}

  for k, v in pairs(ann and ann.args or {}) do
    current[k] = M.render_value(v, text)
  end

  for k, c in pairs(changes) do
    if c == '' then
      current[k] = nil
    else
      current[k] = c
    end
  end

  local args = {}

  for _, k in ipairs(ordered_keys(current)) do
    args[#args + 1] = { k, current[k] }
  end

  return source.annotation(name, args)
end

return M
