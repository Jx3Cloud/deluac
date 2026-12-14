---@mod java-tools.tools.spring.cloud.workspace the services of a workspace
---
---@brief [[
---Finds the Spring Boot services that live together: sibling builds under one parent
---folder, like `shop/orders` and `shop/inventory`, and modules of one build that
---each have their own application.
---
---Each service knows its name (`spring.application.name`, or its folder), its port
---(`server.port`, 8080 by default), its resources folder and the project index that
---holds its code. The list is cached and checked again at most every few seconds.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---@class java-tools.cloud.Service
---@field name string spring.application.name, or the folder name.
---@field dir string The service's own folder.
---@field root string The build root that indexes it; the same as `dir` unless it is a module.
---@field port integer
---@field resources string src/main/resources
---@field props table<string, string> Its Spring config, merged and resolved.

---@class java-tools.cloud.Workspace
---@field parent string
---@field services java-tools.cloud.Service[]
---@field by_name table<string, java-tools.cloud.Service>

-- How long a workspace is trusted before its folders are listed again.
local TTL_MS = 5000

local BUILD_FILES = { 'pom.xml', 'build.gradle', 'build.gradle.kts' }

local cache = {} ---@type table<string, { at: integer, ws: java-tools.cloud.Workspace }>

---@param dir string
---@return string|nil
local function build_file(dir)
  for _, f in ipairs(BUILD_FILES) do
    local p = vim.fs.joinpath(dir, f)

    if util.exists(p) then
      return p
    end
  end
end

---Whether a folder builds a Spring Boot application, from its build file alone.
---@param dir string
---@return boolean
local function is_boot_app(dir)
  local file = build_file(dir)
  local text = file and util.read_file(file) or ''

  -- Libraries in a Boot build use the starters too. An app applies the Boot plugin.
  if file and file:match('pom%.xml$') then
    return text:find('spring-boot-maven-plugin', 1, true) ~= nil
  end

  return text:find('id%s*%(?%s*["\']org%.springframework%.boot["\']') ~= nil
    or text:find("apply plugin: 'org.springframework.boot'", 1, true) ~= nil
end

---Spring config of a service folder, with the active profiles of the environment.
---@param resources string
---@return table<string, string>
local function config_of(resources)
  if not util.is_dir(resources) then
    return {}
  end

  local ok, cfg = pcall(require('java-tools.tools.database.props').load, resources)

  return ok and cfg.props or {}
end

---@param dir string
---@param root string
---@return java-tools.cloud.Service
local function service_at(dir, root)
  local resources = vim.fs.joinpath(dir, 'src', 'main', 'resources')
  local props = config_of(resources)

  return {
    name = props['spring.application.name'] or vim.fs.basename(dir),
    dir = dir,
    root = root,
    port = tonumber(props['server.port'] or '') or 8080,
    resources = resources,
    props = props,
  }
end

---Folders under `parent` that hold a build of their own.
---@param parent string
---@return string[]
local function sibling_builds(parent)
  local out = {}

  for name, kind in vim.fs.dir(parent) do
    if (kind == 'directory' or kind == 'link') and not name:match('^%.') then
      local dir = vim.fs.joinpath(parent, name)

      if build_file(dir) then
        table.insert(out, dir)
      end
    end
  end

  table.sort(out)

  return out
end

---Builds the workspace a project root belongs to.
---@param root string
---@return java-tools.cloud.Workspace
local function discover(root)
  local jdtls = require('java-tools.core.jdtls')
  local project = require('java-tools.core.project')
  local parent = vim.fs.dirname(root)
  local dirs = {}
  local seen = {}

  local function add(dir)
    if not seen[dir] and is_boot_app(dir) then
      seen[dir] = true
      table.insert(dirs, dir)
    end
  end

  -- Modules of this build that are applications of their own.
  for _, file in ipairs(project.get(root).build_files) do
    local dir = vim.fs.dirname(file)

    if dir ~= root then
      add(dir)
    end
  end

  add(root)

  -- Sibling builds count when there are at least two services side by side.
  local siblings = vim.tbl_filter(is_boot_app, sibling_builds(parent))

  if #siblings >= 2 then
    for _, dir in ipairs(siblings) do
      add(dir)
    end
  end

  local ws = { parent = #siblings >= 2 and parent or root, services = {}, by_name = {} }

  for _, dir in ipairs(dirs) do
    local index_root = dir == root and root or jdtls.root(vim.fs.joinpath(dir, 'pom.xml'))
    local svc = service_at(dir, index_root)
    table.insert(ws.services, svc)
    ws.by_name[svc.name] = svc
    ws.by_name[vim.fs.basename(dir)] = ws.by_name[vim.fs.basename(dir)] or svc
  end

  table.sort(ws.services, function(a, b)
    return a.name < b.name
  end)

  return ws
end

---The workspace of a project root, from cache when it is fresh.
---@param root string
---@return java-tools.cloud.Workspace
function M.get(root)
  local hit = cache[root]
  local now = vim.uv.now()

  if hit and now - hit.at < TTL_MS then
    return hit.ws
  end

  local ws = discover(root)
  cache[root] = { at = now, ws = ws }

  return ws
end

---The service a file belongs to, the deepest folder that contains it.
---@param ws java-tools.cloud.Workspace
---@param path string
---@return java-tools.cloud.Service|nil
function M.service_of(ws, path)
  local best

  for _, svc in ipairs(ws.services) do
    if vim.startswith(path, svc.dir .. '/') and (not best or #svc.dir > #best.dir) then
      best = svc
    end
  end

  return best
end

---Finds a service by a name used in code: `orders`, `orders-service`, `lb://orders`,
---`http://orders:8081/api`, or by port: `http://localhost:8081`. Case and a
---`-service` suffix don't matter.
---@param ws java-tools.cloud.Workspace
---@param ref string|nil
---@return java-tools.cloud.Service|nil
function M.find(ws, ref)
  if not ref or ref == '' then
    return nil
  end

  local host = ref:match('^%a[%w+.-]*://([^/:]+)') or ref:match('^([^/:]+)')

  if not host then
    return nil
  end

  host = host:lower()
  local port = tonumber(ref:match('^%a[%w+.-]*://[^/:]+:(%d+)') or '')

  if port and (host == 'localhost' or host == '127.0.0.1') then
    for _, svc in ipairs(ws.services) do
      if svc.port == port then
        return svc
      end
    end

    return nil
  end

  local function bare(s)
    return (s:lower():gsub('[-_]?service$', ''))
  end

  for _, svc in ipairs(ws.services) do
    local names = { svc.name:lower(), vim.fs.basename(svc.dir):lower() }

    for _, n in ipairs(names) do
      if n == host or bare(n) == bare(host) then
        return svc
      end
    end
  end
end

---Where a service's @SpringBootApplication class is.
---@param svc java-tools.cloud.Service
---@return lsp.Location[]|nil
function M.main_location(svc)
  local index = require('java-tools.java.index')

  if not index.is_built(svc.root) then
    return nil
  end

  for _, list in pairs(index.model(svc.root).types) do
    for _, entry in ipairs(list) do
      if vim.startswith(entry.path, svc.dir .. '/') then
        for _, a in ipairs(entry.type.annotations) do
          if a.name == 'SpringBootApplication' then
            return { require('java-tools.java.lsputil').location(entry.path, entry.type.row, entry.type.col) }
          end
        end
      end
    end
  end
end

---Forgets cached workspaces, after a build file or config changed.
function M.clear()
  cache = {}
end

return M
