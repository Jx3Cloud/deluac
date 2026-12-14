---@mod java-tools.tools.test.runner.junit the JUnit libraries a run uses
---
---@brief [[
---The runner jdtls hands out is built for the JUnit Platform that ships with the Java test
---extension. A project on an older Platform (AutoMQ uses 1.10) puts its own engine ahead
---of the runner's launcher and the run dies with `NoClassDefFoundError`. For such a
---project the libraries of the extension replace the project's JUnit Platform and Jupiter
---jars. Jupiter tests written for an older 5.x run on a newer 5.x.
---@brief ]]

local version = require('java-tools.core.version')

local M = {}

-- Libraries that must come from one release: the Platform's engine and the Jupiter engine.
local REPLACED = {
  'junit-platform-engine',
  'junit-platform-commons',
  'junit-platform-launcher',
  'junit-jupiter-api',
  'junit-jupiter-engine',
  'junit-jupiter-params',
}

-- What replaces them, taken from the extension.
local ADDED = {
  'junit-platform-engine',
  'junit-platform-commons',
  'junit-jupiter-api',
  'junit-jupiter-engine',
  'junit-jupiter-params',
}

---Name and version of a jar: `junit-platform-engine-1.10.2.jar` and `junit-platform-engine_1.14.4.jar`.
---@param path string
---@return string|nil name, string|nil version
function M.parse(path)
  return vim.fs.basename(path):match('^(.-)[-_](%d+%.%d+[%w.]*)%.jar$')
end

---The extension's jar of a library, the newest 1.x or 5.x one (the 6.x jars go with another runner).
---@param dir string folder with the extension's jars
---@param name string
---@return string|nil path, string|nil version
local function bundled(dir, name)
  local best, best_version

  for file in vim.fs.dir(dir) do
    local n, v = M.parse(file)

    if n == name and not v:match('^6') and (not best_version or version.compare(v, best_version) > 0) then
      best, best_version = vim.fs.joinpath(dir, file), v
    end
  end

  return best, best_version
end

---Swaps the project's JUnit jars for the extension's when the project's Platform is older.
---@param classpath string[]
---@param dir string|nil folder with the extension's jars
---@return string[]
function M.align(classpath, dir)
  if not dir then
    return classpath
  end

  local _, wanted = bundled(dir, 'junit-platform-engine')
  local own

  for _, p in ipairs(classpath) do
    local name, v = M.parse(p)

    if name == 'junit-platform-engine' then
      own = v
    end
  end

  if not own or not wanted or version.compare(own, wanted) >= 0 then
    return classpath
  end

  local out = {}

  for _, p in ipairs(classpath) do
    if not vim.list_contains(REPLACED, (M.parse(p))) then
      table.insert(out, p)
    end
  end

  for _, name in ipairs(ADDED) do
    local jar = bundled(dir, name)

    if jar then
      table.insert(out, jar)
    end
  end

  return out
end

return M
