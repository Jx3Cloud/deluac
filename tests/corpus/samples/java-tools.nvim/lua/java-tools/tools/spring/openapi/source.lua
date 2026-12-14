---@mod java-tools.tools.spring.openapi.source where the spec comes from
---
---@brief [[
---springdoc writes the spec, this module only finds it. In order:
---
---  1. a running app of the project, through its /v3/api-docs. The port comes from the
---     run tool when it started the app, else from `server.port`
---  2. a spec the build wrote: target/openapi.* from springdoc-openapi-maven-plugin or
---     build/openapi.* from the springdoc Gradle plugin
---  3. a spec file kept in the project, like src/main/resources/static/openapi.yaml
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

local SPRINGDOC = {
  'springdoc-openapi-starter-webmvc-ui',
  'springdoc-openapi-starter-webmvc-api',
  'springdoc-openapi-starter-webflux-ui',
  'springdoc-openapi-starter-webflux-api',
}

---@param root string
---@return boolean
function M.has_springdoc(root)
  local text = require('java-tools.core.project').get(root).text

  for _, artifact in ipairs(SPRINGDOC) do
    if text:find(artifact, 1, true) then
      return true
    end
  end

  return false
end

---The artifact to add for a project without springdoc: WebFlux or WebMvc.
---@param root string
---@return string
function M.springdoc_artifact(root)
  local text = require('java-tools.core.project').get(root).text
  return text:find('webflux', 1, true) and SPRINGDOC[3] or SPRINGDOC[1]
end

---Spring properties of the project, with profiles and placeholders resolved.
---@param root string
---@return table<string, string>
local function properties(root)
  local dir = vim.fs.joinpath(root, 'src', 'main', 'resources')
  return require('java-tools.tools.database.props').load(dir).props
end

---Base URLs where the app of `root` may listen, the run tool's apps first.
---@param root string
---@return string[]
function M.base_urls(root)
  local props = properties(root)
  local context = (props['server.servlet.context-path'] or ''):gsub('/$', '')
  local urls = {}
  local seen = {}

  local function add(port)
    local url = 'http://localhost:' .. port .. context

    if port and not seen[url] then
      seen[url] = true
      urls[#urls + 1] = url
    end
  end

  local ok, process = pcall(require, 'java-tools.tools.run.process')

  if ok then
    for _, app in ipairs(process.list()) do
      if app.root == root and app.status == 'running' and app.port then
        add(app.port)
      end
    end
  end

  add(props['server.port'] or '8080')

  return urls
end

---The api-docs path springdoc serves, `/v3/api-docs` unless the project moved it.
---@param root string
---@return string
function M.docs_path(root)
  return properties(root)['springdoc.api-docs.path'] or '/v3/api-docs'
end

---Spec files the build or the project has, newest first.
---@param root string
---@return string[]
function M.files(root)
  local found = {}

  local candidates = {
    'target/openapi.json',
    'target/openapi.yaml',
    'build/openapi.json',
    'build/openapi.yaml',
    'build/docs/openapi.json',
    'src/main/resources/static/openapi.yaml',
    'src/main/resources/static/openapi.json',
    'src/main/resources/openapi.yaml',
    'src/main/resources/openapi.json',
    'openapi.yaml',
    'openapi.json',
  }

  for _, rel in ipairs(candidates) do
    local path = vim.fs.joinpath(root, rel)

    if util.exists(path) then
      found[#found + 1] = path
    end
  end

  table.sort(found, function(a, b)
    return (util.mtime(a) or 0) > (util.mtime(b) or 0)
  end)

  return found
end

---@class java-tools.openapi.Spec
---@field doc table
---@field text string
---@field origin string URL or path it came from.

---Reads spec text, JSON or YAML.
---@param text string
---@return table|nil doc, string|nil err
function M.parse(text)
  local trimmed = vim.trim(text)

  if trimmed:sub(1, 1) == '{' then
    local ok, doc = pcall(vim.json.decode, trimmed, { luanil = { object = true, array = true } })
    return ok and doc or nil, not ok and tostring(doc) or nil
  end

  return require('java-tools.tools.spring.openapi.yaml').decode(text)
end

---@param path string
---@return java-tools.openapi.Spec|nil spec, string|nil err
function M.read_file(path)
  local text = util.read_file(path)

  if not text then
    return nil, 'cannot read ' .. path
  end

  local doc, err = M.parse(text)

  if not doc then
    return nil, path .. ': ' .. tostring(err)
  end

  return { doc = doc, text = text, origin = path }
end

---Fetches the spec of a running app. Tries each base URL in turn.
---@param root string
---@param cb fun(spec: java-tools.openapi.Spec|nil, err: string|nil)
function M.fetch_live(root, cb)
  local urls = M.base_urls(root)
  local path = M.docs_path(root)
  local i = 0

  local function try_next(last_err)
    i = i + 1
    local base = urls[i]

    if not base then
      return cb(nil, last_err or 'no app is running')
    end

    local url = base .. path

    util.http(url, function(body, err)
      local doc = body and M.parse(body)

      if doc and doc.openapi then
        cb { doc = doc, text = body, origin = url }
      else
        try_next(err or (url .. ' did not answer with OpenAPI'))
      end
    end)
  end

  try_next()
end

---The best spec there is: the running app's, else the newest file.
---@param root string
---@param cb fun(spec: java-tools.openapi.Spec|nil, err: string|nil)
function M.get(root, cb)
  M.fetch_live(root, function(spec, live_err)
    if spec then
      return cb(spec)
    end

    for _, file in ipairs(M.files(root)) do
      local s = M.read_file(file)

      if s then
        return cb(s)
      end
    end

    local hint = M.has_springdoc(root)
        and 'Start the app (:Java run) or generate the spec at build time (:Java openapi build).'
      or 'The project has no springdoc. :Java openapi springdoc adds it.'

    cb(nil, 'No OpenAPI spec found (' .. tostring(live_err) .. '). ' .. hint)
  end)
end

return M
