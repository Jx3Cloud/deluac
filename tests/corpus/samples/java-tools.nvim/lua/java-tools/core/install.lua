---@mod java-tools.install server downloads
---
---@brief [[
---Downloads the servers java-tools runs, with no Mason or package manager needed:
---
---  jdtls        Eclipse JDT Language Server, the Java compiler and analysis engine
---  lombok       Lombok agent, so jdtls sees generated getters, builders and the rest
---  java_debug   Debug adapter bundle from vscode-java-debug
---  java_test    Test runner bundle from vscode-java-test
---  lemminx      XML language server, for schema-aware pom.xml, Spring XML and other XML
---  spring_boot  Spring Boot Language Server and its jdtls bundle, from vscode-spring-boot
---
---Each one goes to `install.dir/<name>/<version>/`. Versions are pinned and can
---be changed with `install.versions`. `:Java install` installs missing ones,
---`:Java install update` moves every component to its latest release.
---
---Every download is checked against the checksum its source publishes, so it also needs
---sha256sum, sha1sum, shasum or openssl. Needs curl, tar and unzip.
---@brief ]]

local config = require('java-tools.config.internal')
local util = require('java-tools.core.util')
local semver = require('java-tools.core.version')

local M = {}

M.components = require('java-tools.core.components').list

local by_name = {}

for _, c in ipairs(M.components) do
  by_name[c.name] = c
end

local STATE = 'installed.json'

---@return table<string, string> version installed per component
local function read_state()
  return util.json(util.read_file(vim.fs.joinpath(config.install.dir, STATE))) or {}
end

local function write_state(state)
  util.write_file(vim.fs.joinpath(config.install.dir, STATE), vim.json.encode(state))
end

---The version a component should be at: the pinned one, or the one `update` installed.
---@param name string
---@return string
function M.wanted(name)
  local function safe(v)
    return semver.safe(v) and v or nil
  end

  return safe(config.install.versions[name]) or safe(read_state()[name]) or by_name[name].version
end

---Folder of an installed component, or nil when it is missing.
---@param name string
---@return string|nil
function M.path(name)
  local c = by_name[name]
  local dir = vim.fs.joinpath(config.install.dir, name, M.wanted(name))

  if c and c.check(dir) then
    return dir
  end
end

---The jdtls bundles a VS Code extension declares in `contributes.javaExtensions`.
---@param name string java_debug, java_test or spring_boot
---@return string[]
function M.java_extensions(name)
  local dir = M.path(name)

  if not dir then
    return {}
  end

  local ext = vim.fs.joinpath(dir, 'extension')
  local pkg = util.json(util.read_file(vim.fs.joinpath(ext, 'package.json'))) or {}
  local jars = {}

  for _, rel in ipairs(vim.tbl_get(pkg, 'contributes', 'javaExtensions') or {}) do
    local jar = vim.fs.normalize(vim.fs.joinpath(ext, rel))

    if util.exists(jar) then
      table.insert(jars, jar)
    end
  end

  return jars
end

---@param all? boolean Include components installed on demand.
---@return string[] names of components that are not installed
function M.missing(all)
  local names = {}

  for _, c in ipairs(M.components) do
    if not M.path(c.name) and (all or not c.on_demand) then
      table.insert(names, c.name)
    end
  end

  return names
end

local running = {} ---@type table<string, fun(err: string|nil)[]>

---Installs one component at a version, calling back once it is there.
---@param name string
---@param version string
---@param cb? fun(err: string|nil)
function M.install_one(name, version, cb)
  local c = by_name[name]
  local key = name .. '@' .. version

  if not semver.safe(version) then
    return (cb or function() end)(('%s is not a usable version of %s'):format(vim.inspect(version), name))
  end

  if running[key] then
    table.insert(running[key], cb or function() end)
    return
  end

  running[key] = { cb or function() end }

  local dest = vim.fs.joinpath(config.install.dir, name, version)
  vim.fn.delete(dest, 'rf')
  vim.fn.mkdir(vim.fs.dirname(dest), 'p')

  local progress = require('java-tools.core.progress')
  local token = progress.begin('Installing ' .. c.desc .. ' ' .. version)

  c.fetch(version, dest, function(err)
    if not err and not c.check(dest) then
      err = 'the download did not contain what was expected'
    end

    progress.finish(token, c.desc .. (err and (' failed: ' .. err) or ' installed'), err ~= nil)

    if err then
      vim.fn.delete(dest, 'rf')
    else
      local state = read_state()
      state[name] = version
      write_state(state)
    end

    local waiting = running[key]
    running[key] = nil

    for _, fn in ipairs(waiting) do
      fn(err)
    end
  end)
end

---Installs every missing component. Calls back once all are done.
---@param names? string[] Only these.
---@param cb? fun(errors: table<string, string>)
function M.ensure(names, cb)
  names = names or M.missing()
  local left = #names
  local errors = {}

  if left == 0 then
    if cb then
      cb(errors)
    end

    return
  end

  for _, name in ipairs(names) do
    M.install_one(name, M.wanted(name), function(err)
      if err then
        errors[name] = err
        util.error(('Could not install %s: %s'):format(name, err))
      end

      left = left - 1

      if left == 0 and cb then
        cb(errors)
      end
    end)
  end
end

---Calls `cb` with the path of a component, installing it first when it is missing.
---Tools use it for servers they only need sometimes.
---@param name string
---@param cb fun(path: string|nil)
function M.with(name, cb)
  local path = M.path(name)

  if path then
    return cb(path)
  end

  M.install_one(name, M.wanted(name), function(err)
    cb(not err and M.path(name) or nil)
  end)
end

---Moves every component, or the named ones, to its latest release.
---@param names? string[]
function M.update(names)
  names = names and #names > 0 and names or vim.tbl_map(function(c)
    return c.name
  end, M.components)

  for _, name in ipairs(names) do
    local c = by_name[name]

    if not c then
      util.warn('Unknown component ' .. name)
    elseif config.install.versions[name] then
      util.notify(name .. ' is pinned to ' .. config.install.versions[name] .. ' in your config')
    else
      c.latest(function(version)
        if not semver.safe(version) then
          util.warn('Could not find the latest ' .. name)
        elseif version == M.wanted(name) and M.path(name) then
          util.notify(name .. ' is up to date (' .. version .. ')')
        else
          M.install_one(name, version, function(err)
            if not err then
              util.notify(('%s %s installed. :Java restart to use it.'):format(name, version))
            end
          end)
        end
      end)
    end
  end
end

---@return string[] lines describing each component
function M.status()
  local lines = {}

  for _, c in ipairs(M.components) do
    local path = M.path(c.name)
    table.insert(
      lines,
      ('%-12s %-10s %s'):format(c.name, M.wanted(c.name), path and path or 'not installed (:Java install)')
    )
  end

  return lines
end

return M
