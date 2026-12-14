---@mod java-tools.tools.spring.cloud.endpoints request mappings of each service
---
---@brief [[
---The endpoints a service serves, from the project index, and the matching of a
---client's path against them. Paths compare segment by segment: `{id}`, `{id:\d+}`
---and `*` match any one segment, `**` matches the rest, and a trailing slash doesn't
---count.
---@brief ]]

local M = {}

---@class java-tools.cloud.Endpoint
---@field verb string GET, POST, ... or ANY
---@field path string
---@field service java-tools.cloud.Service
---@field mapping java-tools.index.Mapping

---Splits a path into comparable segments.
---@param path string
---@return string[]
function M.segments(path)
  local out = {}

  for seg in (path or ''):gsub('%?.*$', ''):gmatch('[^/]+') do
    if seg:match('^{.*}$') or seg == '*' then
      seg = '{}'
    end

    table.insert(out, seg)
  end

  return out
end

---Whether a client path reaches an endpoint path.
---@param client_path string
---@param endpoint_path string
---@return boolean
function M.path_matches(client_path, endpoint_path)
  local a, b = M.segments(client_path), M.segments(endpoint_path)

  for i = 1, math.max(#a, #b) do
    local x, y = a[i], b[i]

    if y == '**' or x == '**' then
      return true
    end

    if x == nil or y == nil then
      return false
    end

    if x ~= y and x ~= '{}' and y ~= '{}' then
      return false
    end
  end

  return true
end

---@param a string
---@param b string
---@return boolean
local function verb_matches(a, b)
  return a == 'ANY' or b == 'ANY' or a == b
end

---Endpoints of a service. Mappings of other modules in the same build are left out.
---@param svc java-tools.cloud.Service
---@return java-tools.cloud.Endpoint[]
function M.of(svc)
  local index = require('java-tools.java.index')

  if not index.is_built(svc.root) then
    index.get(svc.root)
    return {}
  end

  local out = {}

  for _, m in ipairs(index.model(svc.root).mappings) do
    if vim.startswith(m.path_file, svc.dir .. '/') then
      table.insert(out, { verb = m.verb, path = m.path, service = svc, mapping = m })
    end
  end

  return out
end

---Endpoints of a service that a call with `verb` and `path` reaches.
---@param svc java-tools.cloud.Service
---@param verb string
---@param path string
---@return java-tools.cloud.Endpoint[]
function M.matching(svc, verb, path)
  local out = {}

  for _, ep in ipairs(M.of(svc)) do
    if verb_matches(verb, ep.verb) and M.path_matches(path, ep.path) then
      table.insert(out, ep)
    end
  end

  return out
end

---Joins a base path and a sub path with exactly one slash between them.
---@param base string|nil
---@param sub string|nil
---@return string
function M.join(base, sub)
  base = (base or ''):gsub('/+$', '')
  sub = sub or ''

  if sub ~= '' and not sub:match('^/') then
    sub = '/' .. sub
  end

  local joined = base .. sub

  return joined == '' and '/' or joined
end

return M
