---@mod java-tools.tools.spring.http.request requests for controller methods
---
---@brief [[
---Turns a request mapping of the project index into an `.http` request: the verb, the
---path with `{{variables}}` for path variables, a bearer token header when the project
---uses Spring Security, and a JSON skeleton for a `@RequestBody` parameter built from the
---fields of its type.
---@brief ]]

local index = require('java-tools.java.index')
local scanner = require('java-tools.java.scanner')
local yaml = require('java-tools.tools.spring.openapi.yaml')

local M = {}

---@param root string
---@return boolean
local function secured(root)
  return require('java-tools.core.project').get(root).uses.security == true
end

---An empty value for a field of the given Java type.
---@param ty string
---@return any
local function blank(ty)
  local s = scanner.simple(ty)

  local number = s:match('^[Ii]nt') or s:match('^[Ll]ong') or s:match('^[Dd]ouble') or s:match('^[Ff]loat')

  if number or s == 'BigDecimal' then
    return 0
  elseif s:match('^[Bb]oolean') then
    return false
  elseif scanner.is_collection(ty) then
    return yaml.list()
  end

  return ''
end

---The JSON skeleton of a body type found in the project, as lines.
---@param root string
---@param ty string
---@return string[]
local function skeleton(root, ty)
  local found = index.model(root).types[scanner.simple(ty)]
  local body = yaml.map()

  for _, f in ipairs(found and found[1].type.fields or {}) do
    if not f.modifiers.static then
      body[f.name] = blank(f.type)
    end
  end

  return vim.split(vim.trim(yaml.encode_json(body)), '\n', { plain = true })
end

---The `@RequestBody` parameter of a method.
---@param method java-tools.java.Method
---@return java-tools.java.Param|nil
local function body_param(method)
  for _, p in ipairs(method.params) do
    if scanner.find(p.annotations, 'RequestBody') then
      return p
    end
  end
end

---The request for a mapping.
---@param root string
---@param m java-tools.index.Mapping
---@return java-tools.http.Request
function M.of(root, m)
  local context = require('java-tools.tools.flyway.schema').app_property(root, 'server.servlet.context-path') or ''
  local path = m.path:gsub('{([^}:]+)[^}]*}', '{{%1}}')
  local headers = {}

  if secured(root) then
    headers[#headers + 1] = { 'Authorization', 'Bearer {{token}}' }
  end

  local param = body_param(m.method)

  if param then
    headers[#headers + 1] = { 'Content-Type', 'application/json' }
  end

  return {
    name = m.type.name .. '_' .. m.method.name,
    title = m.type.name .. '#' .. m.method.name,
    verb = m.verb == 'ANY' and 'GET' or m.verb,
    url = '{{host}}' .. context .. path,
    headers = headers,
    body = param and skeleton(root, param.type) or nil,
  }
end

---The environment variables the request of a project needs.
---@param root string
---@return table<string, string>
function M.vars(root)
  local vars = { host = require('java-tools.tools.spring.http.env').host(root) }

  if secured(root) then
    vars.token = ''
  end

  return vars
end

---Finds the mapping of the method that starts on a row of a file.
---@param root string
---@param path string
---@param row integer 0-based.
---@return java-tools.index.Mapping|nil
function M.mapping_at(root, path, row)
  for _, m in ipairs(index.model(root).mappings) do
    if m.path_file == path and m.method.row == row then
      return m
    end
  end
end

return M
