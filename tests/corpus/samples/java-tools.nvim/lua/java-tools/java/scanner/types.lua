---@mod java-tools.java.scanner.types Annotation and type helpers
---
---@brief [[
---Lookups on scanned annotations and string based helpers for Java type names.
---@brief ]]

local M = {}

---The annotation named `name` (simple or qualified), or nil.
---@param anns java-tools.java.Annotation[]|nil
---@param name string
---@return java-tools.java.Annotation|nil
function M.find(anns, name)
  for _, a in ipairs(anns or {}) do
    if a.name == name or a.qualified == name then
      return a
    end
  end
end

---@param anns java-tools.java.Annotation[]|nil
---@param names string[]
---@return java-tools.java.Annotation|nil
function M.find_any(anns, names)
  for _, a in ipairs(anns or {}) do
    for _, name in ipairs(names) do
      if a.name == name then
        return a
      end
    end
  end
end

---A string argument of an annotation. `value` by default.
---@param ann java-tools.java.Annotation|nil
---@param key? string
---@return string|nil
function M.arg_string(ann, key)
  local v = ann and ann.args[key or 'value']

  if not v then
    return nil
  end

  if v.kind == 'string' then
    return v.value
  elseif v.kind == 'array' and v.value[1] and v.value[1].kind == 'string' then
    return v.value[1].value
  end
end

---Every string of an argument, for arrays like `@GetMapping({"/a", "/b"})`.
---@param ann java-tools.java.Annotation|nil
---@param key? string
---@return string[]
function M.arg_strings(ann, key)
  local v = ann and ann.args[key or 'value']

  if not v then
    return {}
  end

  if v.kind == 'string' then
    return { v.value }
  elseif v.kind == 'array' then
    local out = {}

    for _, item in ipairs(v.value) do
      if item.kind == 'string' then
        out[#out + 1] = item.value
      end
    end

    return out
  end

  return {}
end

---The text of a non-string argument, like `FetchType.LAZY` or `true`.
---@param ann java-tools.java.Annotation|nil
---@param key string
---@return string|nil
function M.arg_text(ann, key)
  local v = ann and ann.args[key]

  if v and v.kind == 'expr' then
    return v.value
  elseif v and v.kind == 'array' then
    local parts = {}

    for _, item in ipairs(v.value) do
      parts[#parts + 1] = item.kind == 'expr' and item.value or tostring(item.value)
    end

    return table.concat(parts, ',')
  end
end

---Splits a type into its raw name and type arguments: `Map<String, List<Job>>` gives
---`Map` and `{ 'String', 'List<Job>' }`.
---@param ty string
---@return string raw, string[] args
function M.type_args(ty)
  local raw = ty:match('^([%w_.$]+)') or ty
  local open = ty:find('<', 1, true)

  if not open then
    return raw, {}
  end

  local inner = ty:sub(open + 1, (ty:find('>[^>]*$') or #ty + 1) - 1)
  local args, depth, cur = {}, 0, {}

  for ch in inner:gmatch('.') do
    if ch == '<' then
      depth = depth + 1
    elseif ch == '>' then
      depth = depth - 1
    end

    if ch == ',' and depth == 0 then
      args[#args + 1] = vim.trim(table.concat(cur))
      cur = {}
    else
      cur[#cur + 1] = ch
    end
  end

  if #cur > 0 then
    args[#args + 1] = vim.trim(table.concat(cur))
  end

  return raw, args
end

---Simple name of a possibly qualified, generic or array type: `java.util.List<Job>[]` gives `List`.
---@param ty string
---@return string
function M.simple(ty)
  local raw = ty:match('^([%w_.$]+)') or ty
  return raw:match('([%w_$]+)$') or raw
end

-- Wrappers whose first type argument is the element: collections, pages, streams,
-- Optional and the reactive types.
local WRAPPERS = {
  List = true,
  Set = true,
  Collection = true,
  SortedSet = true,
  Iterable = true,
  Optional = true,
  Page = true,
  Slice = true,
  Stream = true,
  Mono = true,
  Flux = true,
}

---The element type of a collection, array, page, stream or Optional; the type itself otherwise.
---@param ty string
---@return string
function M.element(ty)
  local raw, args = M.type_args(ty)
  local s = M.simple(raw)

  if ty:match('%[%]$') then
    return M.simple(ty:gsub('%[%]$', ''))
  end

  if WRAPPERS[s] and args[1] then
    return M.simple(args[1])
  end

  if s == 'Map' and args[2] then
    return M.simple(args[2])
  end

  return s
end

---Whether a type is a collection (for to-many relations).
---@param ty string
---@return boolean
function M.is_collection(ty)
  local s = M.simple(ty)
  return s == 'List' or s == 'Set' or s == 'Collection' or s == 'SortedSet' or s == 'Map' or ty:match('%[%]$') ~= nil
end

return M
