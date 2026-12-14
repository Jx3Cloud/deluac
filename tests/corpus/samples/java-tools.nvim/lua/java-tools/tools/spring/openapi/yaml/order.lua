---@mod java-tools.tools.spring.openapi.yaml.order key order

local M = {}

M.LIST_MT = { __list = true }

local LIST_MT = M.LIST_MT

---A table that keeps its keys in insertion order.
---@return table
function M.map()
  local keys = {}

  return setmetatable({}, {
    __order = keys,
    __newindex = function(t, k, v)
      if v ~= nil then
        keys[#keys + 1] = k
      end

      rawset(t, k, v)
    end,
  })
end

---An array that encodes as `[]` when empty.
---@param t? any[]
---@return any[]
function M.list(t)
  return setmetatable(t or {}, LIST_MT)
end

local KEY_ORDER = {}

for i, k in ipairs {
  'openapi',
  'info',
  'title',
  'description',
  'version',
  'jsonSchemaDialect',
  'servers',
  'url',
  'security',
  'tags',
  'name',
  'in',
  'paths',
  'summary',
  'operationId',
  'deprecated',
  'parameters',
  'required',
  'requestBody',
  'responses',
  'content',
  'schema',
  '$ref',
  'type',
  'format',
  'enum',
  'default',
  'items',
  'uniqueItems',
  'minItems',
  'maxItems',
  'minLength',
  'maxLength',
  'minimum',
  'maximum',
  'exclusiveMinimum',
  'exclusiveMaximum',
  'pattern',
  'readOnly',
  'writeOnly',
  'properties',
  'additionalProperties',
  'allOf',
  'oneOf',
  'components',
  'schemas',
  'securitySchemes',
  'scheme',
  'bearerFormat',
} do
  KEY_ORDER[k] = i
end

local VERB_ORDER = { get = 1, put = 2, post = 3, delete = 4, options = 5, head = 6, patch = 7, trace = 8 }

function M.is_list(t)
  local mt = getmetatable(t)

  if mt and mt.__list then
    return true
  end

  if mt and mt.__order then
    return false
  end

  if next(t) == nil then
    return false
  end

  local n = 0

  for k in pairs(t) do
    if type(k) ~= 'number' then
      return false
    end

    n = n + 1
  end

  return n == #t
end

---Keys of a table in output order.
---@param t table
---@return any[]
function M.keys(t)
  local mt = getmetatable(t)

  if mt and mt.__order then
    local seen, out = {}, {}

    for _, k in ipairs(mt.__order) do
      if rawget(t, k) ~= nil and not seen[k] then
        seen[k] = true
        out[#out + 1] = k
      end
    end

    return out
  end

  local keys = vim.tbl_keys(t)

  table.sort(keys, function(a, b)
    a, b = tostring(a), tostring(b)
    local va, vb = VERB_ORDER[a], VERB_ORDER[b]

    if va and vb then
      return va < vb
    end

    local oa, ob = KEY_ORDER[a], KEY_ORDER[b]

    if oa and ob then
      return oa < ob
    elseif oa then
      return true
    elseif ob then
      return false
    end

    return a < b
  end)

  return keys
end

return M
