---@mod java-tools.tools.spring.http.env the http-client.env.json next to the requests
---
---@brief [[
---Keeps a `local` environment in `http-client.env.json` with the `host` the requests use
---and, for secured APIs, an empty `token` to fill in. An empty `token` goes away again
---once the API is no longer secured, and a token you filled in stays. The file is merged,
---never replaced:
---other environments, other keys and values the user typed stay. A value is only changed
---when it is the `http://localhost:port` this module wrote itself, so a new port is picked
---up and a host the user chose is left alone. A file that is not valid JSON is not touched.
---@brief ]]

local util = require('java-tools.core.util')
local yaml = require('java-tools.tools.spring.openapi.yaml')

local M = {}

M.FILE = 'http-client.env.json'
M.ENV = 'local'

---The base URL of the app: its port when the run tool has it running, else `server.port`.
---@param root string
---@return string
function M.host(root)
  for _, app in ipairs(require('java-tools.tools.run.process').list()) do
    if app.root == root and app.port and (app.status == 'running' or app.status == 'starting') then
      return ('http://localhost:%d'):format(app.port)
    end
  end

  return ('http://localhost:%s'):format(require('java-tools.tools.spring.actions.config').port(root))
end

---Marks the empty arrays of a decoded document as lists, so they are written back as `[]`.
---Neovim decodes `[]` to a plain empty table and `{}` to an empty dictionary.
---@param value any
---@return any
local function tag_arrays(value)
  if type(value) ~= 'table' then
    return value
  end

  if next(value) == nil and getmetatable(value) == nil then
    return yaml.list()
  end

  for k, v in pairs(value) do
    value[k] = tag_arrays(v)
  end

  return value
end

---Reads the JSON object in a file's text, nil when it is not one.
---@param text string
---@return table|nil
function M.decode(text)
  local ok, doc = pcall(vim.json.decode, text)

  return ok and type(doc) == 'table' and tag_arrays(doc) or nil
end

---Whether a host value is one this module would have written.
---@param value any
---@return boolean
local function ours(value)
  return type(value) == 'string' and value:match('^http://localhost:%d+$') ~= nil
end

---Merges the variables into the `local` environment of a decoded file.
---@param doc table
---@param vars table<string, string>
local function merge(doc, vars)
  if type(doc[M.ENV]) ~= 'table' then
    doc[M.ENV] = {}
  end

  local env = doc[M.ENV]

  for key, value in pairs(vars) do
    if env[key] == nil or (key == 'host' and ours(env[key])) then
      env[key] = value
    end
  end

  -- The empty placeholder this module adds for secured APIs, when they no longer are.
  if vars.token == nil and env.token == '' then
    env.token = nil
  end
end

---Writes the variables into `{dir}/http-client.env.json`.
---@param dir string
---@param vars table<string, string> Like `{ host = 'http://localhost:8080', token = '' }`.
---@return boolean written, string|nil why
function M.update(dir, vars)
  local path = vim.fs.joinpath(dir, M.FILE)
  local text = util.read_file(path)
  local doc = {}

  if text and vim.trim(text) ~= '' then
    doc = M.decode(text)

    if not doc then
      return false, path .. ' is not a JSON object, so it was left as it is'
    end
  end

  merge(doc, vars)

  -- The file is where a token goes, so only its owner reads it.
  return util.write_file(path, yaml.encode_json(doc), { private = true }), nil
end

---The string variables of the `local` environment of the nearest environment file at or
---above a directory, for runners that cannot read `http-client.env.json` themselves.
---@param dir string
---@return table<string, string>
function M.vars(dir)
  local path = vim.fs.find(M.FILE, { path = dir, upward = true, type = 'file' })[1]
  local doc = path and M.decode(util.read_file(path) or '') or {}
  local vars = {}

  for key, value in pairs(type(doc[M.ENV]) == 'table' and doc[M.ENV] or {}) do
    if type(value) == 'string' then
      vars[key] = value
    end
  end

  return vars
end

return M
