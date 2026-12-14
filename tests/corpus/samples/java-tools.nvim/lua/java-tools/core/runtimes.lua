---@mod java-tools.runtimes JDK discovery
---
---@brief [[
---Finds installed JDKs so jdtls can build each project with the Java version it asks for.
---
---It looks in JAVA_HOME, SDKMAN, asdf, mise, ~/.jdks, /usr/lib/jvm,
---/Library/Java/JavaVirtualMachines and the java on PATH. The `release` file in each JDK
---gives its version.
---@brief ]]

local config = require('java-tools.config.internal')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.Jdk
---@field path string JDK home
---@field version string like `21.0.5`
---@field major integer
---@field java string the java executable

---@param home string
---@return java-tools.Jdk|nil
local function probe(home)
  home = vim.fs.normalize(home)
  local java = vim.fs.joinpath(home, 'bin', util.is_win and 'java.exe' or 'java')

  if vim.fn.executable(java) ~= 1 then
    return nil
  end

  local release = util.read_file(vim.fs.joinpath(home, 'release')) or ''
  local version = release:match('JAVA_VERSION="([^"]+)"')

  if not version then
    return nil
  end

  local major = require('java-tools.core.version').java(version)

  if not major then
    return nil
  end

  return { path = home, version = version, major = major, java = java }
end

local cache ---@type java-tools.Jdk[]|nil

---Every JDK found, newest first. Real paths are deduplicated.
---@return java-tools.Jdk[]
function M.find()
  if cache then
    return cache
  end

  local homes = {}
  local home = vim.env.HOME or ''

  if vim.env.JAVA_HOME then
    table.insert(homes, vim.env.JAVA_HOME)
  end

  local parents = {
    vim.fs.joinpath(home, '.sdkman', 'candidates', 'java'),
    vim.fs.joinpath(home, '.asdf', 'installs', 'java'),
    vim.fs.joinpath(home, '.local', 'share', 'mise', 'installs', 'java'),
    vim.fs.joinpath(home, '.jdks'),
    vim.fs.joinpath(home, '.gradle', 'jdks'),
    '/usr/lib/jvm',
    '/opt/java',
  }

  for _, parent in ipairs(parents) do
    if util.is_dir(parent) then
      for name, kind in vim.fs.dir(parent) do
        if (kind == 'directory' or kind == 'link') and name ~= 'current' then
          table.insert(homes, vim.fs.joinpath(parent, name))
        end
      end
    end
  end

  local mac = '/Library/Java/JavaVirtualMachines'

  if util.is_dir(mac) then
    for name in vim.fs.dir(mac) do
      table.insert(homes, vim.fs.joinpath(mac, name, 'Contents', 'Home'))
    end
  end

  local on_path = vim.fn.exepath('java')

  if on_path ~= '' then
    table.insert(homes, vim.fs.dirname(vim.fs.dirname(vim.uv.fs_realpath(on_path) or on_path)))
  end

  local seen = {}
  local found = {}

  for _, h in ipairs(homes) do
    local real = vim.uv.fs_realpath(h)

    if real and not seen[real] then
      seen[real] = true
      local jdk = probe(real)

      if jdk then
        table.insert(found, jdk)
      end
    end
  end

  table.sort(found, function(a, b)
    return vim.version.cmp(a.version, b.version) > 0
  end)

  cache = found

  return found
end

---The java that runs the servers: the configured one, or the newest JDK 21+.
---@return string|nil java, string|nil err
function M.server_java()
  if config.java then
    return config.java
  end

  for _, jdk in ipairs(M.find()) do
    if jdk.major >= 21 then
      return jdk.java
    end
  end

  return nil, 'No JDK 21 or newer found. jdtls needs one to run. Set `java` in vim.g.java_tools.'
end

-- Long enough for a cold JVM, short enough that jdtls does not wait on a stuck one.
local ACCEPTS_TIMEOUT = 3000

local FLAGS_FILE = vim.fs.joinpath(vim.fn.stdpath('cache') --[[@as string]], 'java-tools', 'jvm-flags.json')

---Whether a java accepts some JVM flags. JDKs drop diagnostic and experimental flags
---between releases, and an unknown flag stops the JVM from starting at all. Each
---answer is asked once per java binary and kept on disk until the binary changes.
---@param java string
---@param flags string[]
---@return boolean
function M.accepts(java, flags)
  local known = util.json(util.read_file(FLAGS_FILE)) or {}
  local key = ('%s@%s|%s'):format(java, tostring(util.mtime(java)), table.concat(flags, ' '))

  if known[key] == nil then
    local cmd = vim.list_extend({ java }, flags)
    table.insert(cmd, '-version')
    local res = vim.system(cmd):wait(ACCEPTS_TIMEOUT)

    -- A java that is too slow to answer is not remembered as refusing the flags.
    if res.signal ~= 0 then
      return false
    end

    known[key] = res.code == 0
    pcall(util.write_file, FLAGS_FILE, vim.json.encode(known))
  end

  return known[key]
end

---Runtimes for `java.configuration.runtimes`, one per Java major version.
---@return java-tools.Runtime[]
function M.runtimes()
  if type(config.runtimes) == 'table' then
    return config.runtimes --[[@as java-tools.Runtime[] ]]
  end

  local by_major = {}
  local list = {}

  for _, jdk in ipairs(M.find()) do
    if not by_major[jdk.major] then
      by_major[jdk.major] = true
      local name = jdk.major <= 8 and ('JavaSE-1.' .. jdk.major) or ('JavaSE-' .. jdk.major)
      table.insert(list, { name = name, path = jdk.path })
    end
  end

  if list[1] then
    list[1].default = true
  end

  return list
end

---Forgets the JDKs found, after one was installed.
function M.clear()
  cache = nil
end

---The JDK for a major version, or the newest one.
---@param major? integer
---@return java-tools.Jdk|nil
function M.jdk(major)
  for _, jdk in ipairs(M.find()) do
    if not major or jdk.major == major then
      return jdk
    end
  end
end

return M
