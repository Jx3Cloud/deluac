---@mod java-tools.tools.database.drivers JDBC driver jars
---
---@brief [[
---Finds JDBC driver jars without installing anything: first in the project's own
---runtime classpath from jdtls, then in the local Maven (~/.m2) and Gradle caches.
---When a driver is nowhere, it can be downloaded from Maven Central into the cache.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---Newest version folder name in a directory of versions.
---@param dir string
---@return string|nil
local function newest(dir)
  local best

  for name, kind in vim.fs.dir(dir) do
    if kind == 'directory' and name:match('^%d') and not name:find('SNAPSHOT', 1, true) then
      if not best or vim.version.cmp(name:gsub('[^%d.].*$', ''), best:gsub('[^%d.].*$', '')) > 0 then
        best = name
      end
    end
  end

  return best
end

---Jar of a `group:artifact` in the local Maven repository.
---@param ga string
---@return string|nil
function M.from_m2(ga)
  local group, artifact = ga:match('^([^:]+):(.+)$')
  local base = vim.fs.joinpath(vim.env.HOME or '', '.m2', 'repository', (group:gsub('%.', '/')), artifact)

  if not util.is_dir(base) then
    return nil
  end

  local version = newest(base)
  local jar = version and vim.fs.joinpath(base, version, artifact .. '-' .. version .. '.jar')

  return jar and util.exists(jar) and jar or nil
end

---Jar of a `group:artifact` in the Gradle cache.
---@param ga string
---@return string|nil
function M.from_gradle(ga)
  local group, artifact = ga:match('^([^:]+):(.+)$')
  local base = vim.fs.joinpath(vim.env.HOME or '', '.gradle', 'caches', 'modules-2', 'files-2.1', group, artifact)

  if not util.is_dir(base) then
    return nil
  end

  local version = newest(base)

  if not version then
    return nil
  end

  for hash in vim.fs.dir(vim.fs.joinpath(base, version)) do
    local jar = vim.fs.joinpath(base, version, hash, artifact .. '-' .. version .. '.jar')

    if util.exists(jar) then
      return jar
    end
  end
end

---Jar of a `group:artifact` downloaded earlier by `download`.
---@param ga string
---@return string|nil
function M.from_cache(ga)
  local dir = M.cache_dir()
  local artifact = ga:match(':(.+)$')

  for name in vim.fs.dir(dir) do
    if name:match('^' .. util.pesc(artifact) .. '%-%d.*%.jar$') then
      return vim.fs.joinpath(dir, name)
    end
  end
end

function M.cache_dir()
  local dir = vim.fs.joinpath(vim.fn.stdpath('cache') --[[@as string]], 'java-tools', 'db', 'drivers')
  vim.fn.mkdir(dir, 'p')
  return dir
end

---Whether a classpath entry is the jar of a driver, by file name.
---@param jar string
---@param driver table from sources.DRIVERS
---@return boolean
local function is_driver_jar(jar, driver)
  local base = vim.fs.basename(jar)

  if base:match('%-sources%.jar$') or base:match('%-javadoc%.jar$') then
    return false
  end

  for _, ga in ipairs(driver.artifacts) do
    local artifact = ga:match(':(.+)$')

    if base:match('^' .. util.pesc(artifact) .. '%-%d') then
      return true
    end
  end

  return false
end

---Jars for a driver from jdtls, then the local caches. Calls back on the main loop.
---@param root string
---@param driver table from sources.DRIVERS
---@param cb fun(jars: string[])
function M.find(root, driver, cb)
  local function local_jars()
    local jars = {}

    for _, ga in ipairs(driver.artifacts) do
      local jar = M.from_m2(ga) or M.from_gradle(ga) or M.from_cache(ga)

      if jar then
        table.insert(jars, jar)

        -- One artifact is enough unless the driver is split (Derby).
        if driver.name ~= 'Derby' then
          break
        end
      end
    end

    return jars
  end

  local ok, jdtls = pcall(require, 'java-tools.core.jdtls')
  local client = ok
    and vim.iter(vim.lsp.get_clients { name = 'jdtls' }):find(function(c)
      return c.root_dir == root
    end)

  if not client then
    cb(local_jars())
    return
  end

  -- getClasspaths wants a file of the project. Any Java source works.
  local file = vim.fs.find(function(name)
    return name:match('%.java$') ~= nil
  end, { path = vim.fs.joinpath(root, 'src'), type = 'file', limit = 1 })[1]

  if not file then
    cb(local_jars())
    return
  end

  local answered = false
  local timer = vim.defer_fn(function()
    if not answered then
      answered = true
      cb(local_jars())
    end
  end, 3000)

  jdtls.execute(
    'java.project.getClasspaths',
    { vim.uri_from_fname(file), vim.json.encode { scope = 'runtime' } },
    function(err, res)
      if answered then
        return
      end

      answered = true
      pcall(vim.uv.timer_stop, timer)
      local jars = {}

      for _, entry in ipairs(not err and res and res.classpaths or {}) do
        if is_driver_jar(entry, driver) then
          table.insert(jars, entry)
        end
      end

      cb(#jars > 0 and jars or local_jars())
    end
  )
end

---Downloads the newest release of a driver from Maven Central into the cache. The jar is
---checked against the checksum Maven Central publishes before it is kept.
---@param driver table from sources.DRIVERS
---@param cb fun(jar: string|nil, err: string|nil)
function M.download(driver, cb)
  local ga = driver.artifacts[1]
  local group, artifact = ga:match('^([^:]+):(.+)$')
  local base = ('https://repo1.maven.org/maven2/%s/%s/'):format(group:gsub('%.', '/'), artifact)

  util.http(base .. 'maven-metadata.xml', function(body, err)
    local version = require('java-tools.core.version').maven_release(body)

    if not version then
      return cb(nil, err or 'no usable release in maven-metadata.xml')
    end

    local file = vim.fs.joinpath(M.cache_dir(), artifact .. '-' .. version .. '.jar')
    local url = base .. version .. '/' .. artifact .. '-' .. version .. '.jar'
    local download = require('java-tools.core.download')
    local progress = require('java-tools.core.progress')
    local token = progress.begin('Downloading ' .. driver.name .. ' driver ' .. version)

    download.file(url, file, { checksum = download.maven_sums(url) }, function(err2)
      progress.finish(token, driver.name .. ' driver ' .. (err2 and 'failed' or 'ready'), err2 ~= nil)
      cb(not err2 and file or nil, err2)
    end)
  end)
end

return M
