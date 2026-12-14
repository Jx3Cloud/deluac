---@mod java-tools.jvms running JVMs and JDK tools
---
---@brief [[
---Finds the JDK a project runs on, its tools (`jcmd`, `jfr`), and the JVMs `jcmd -l` lists, the
---ones that belong to apps of the run tool first. Thread dumps, flight recordings and heap
---dumps all pick their JVM here.
---@brief ]]

local exec = require('java-tools.core.exec')

local M = {}

---@class java-tools.Jvm
---@field pid integer
---@field label string
---@field app? string Name of the run tool app it belongs to.

---The JDK the project runs on, or the newest one found.
---@param root string
---@return java-tools.Jdk|nil
function M.jdk(root)
  local runtimes = require('java-tools.core.runtimes')
  local wanted = require('java-tools.core.version').java(require('java-tools.core.project').get(root).java_version)

  return wanted and runtimes.jdk(wanted) or runtimes.jdk()
end

---A tool of the project's JDK, like `jcmd` or `jfr`.
---@param root string
---@param name string
---@return string|nil path Nil when the JDK has no such tool.
function M.tool(root, name)
  local jdk = M.jdk(root)
  local candidate = jdk and vim.fs.joinpath(vim.fs.dirname(jdk.java), name)

  return candidate and vim.fn.executable(candidate) == 1 and candidate or nil
end

---The jcmd of the JDK the project runs on, or the one on the PATH.
---@param root string
---@return string
function M.jcmd(root)
  return M.tool(root, 'jcmd') or 'jcmd'
end

---Java major a run configuration starts with: its own JDK when it sets one, else the project's.
---@param root string
---@param cfg? java-tools.run.Config
---@return integer|nil
function M.major(root, cfg)
  local runtimes = require('java-tools.core.runtimes')

  if cfg and cfg.jdk and cfg.jdk ~= '' then
    local home = vim.uv.fs_realpath(cfg.jdk)

    for _, jdk in ipairs(runtimes.find()) do
      if jdk.path == home or jdk.path == vim.fs.normalize(cfg.jdk) then
        return jdk.major
      end
    end
  end

  local jdk = M.jdk(root)
  local project = require('java-tools.core.project').get(root)

  return jdk and jdk.major or require('java-tools.core.version').java(project.java_version)
end

---Every pid under `pid` in the process tree, `pid` included.
---@param ps string Output of `ps -e -o pid=,ppid=`.
---@param pid integer
---@return table<integer, boolean>
local function family(ps, pid)
  local out = { [pid] = true }
  local parent_of = {}

  for child, parent in ps:gmatch('(%d+)%s+(%d+)') do
    parent_of[tonumber(child)] = tonumber(parent)
  end

  local changed = true

  while changed do
    changed = false

    for child, parent in pairs(parent_of) do
      if out[parent] and not out[child] then
        out[child], changed = true, true
      end
    end
  end

  return out
end

-- Short-lived JDK tools that `jcmd -l` lists while they run. The source launcher is an app and stays.
local TOOL_MAINS = { 'sun.tools.jcmd.JCmd', 'com.sun.tools.javac.Main', 'jdk.jfr.internal.tool.Main' }

---Whether the main of a `jcmd -l` line is jcmd, jfr or javac, not an app.
---@param main string
---@return boolean
function M.is_tool(main)
  return vim.iter(TOOL_MAINS):any(function(name)
    return main:find(name, 1, true) ~= nil
  end)
end

---The JVMs of a `jcmd -l` listing, the ones that belong to running apps first.
---@param listing string
---@param apps { name: string, family: table<integer, boolean> }[]
---@return java-tools.Jvm[]
function M.parse(listing, apps)
  local own, others = {}, {}

  for pid, main in listing:gmatch('(%d+)%s+([^\n]*)') do
    pid = tonumber(pid)

    if not M.is_tool(main) then
      local jvm = { pid = pid, label = ('%d  %s'):format(pid, main ~= '' and main or 'JVM') }

      for _, app in ipairs(apps) do
        if app.family[pid] then
          jvm.app = app.name
          jvm.label = jvm.label .. ('  (run: %s)'):format(app.name)
        end
      end

      table.insert(jvm.app and own or others, jvm)
    end
  end

  return vim.list_extend(own, others)
end

---The JVMs `jcmd -l` lists, the ones that belong to running apps first. Both commands
---run without blocking, since `jcmd -l` takes a few hundred milliseconds.
---@param root string
---@param cb fun(jvms: java-tools.Jvm[])
function M.list(root, cb)
  local running = vim.tbl_filter(function(app)
    return app.pid and (app.status == 'running' or app.status == 'starting')
  end, require('java-tools.tools.run.process').list())

  exec.run({ M.jcmd(root), '-l' }, nil, function(listing)
    if #running == 0 then
      return cb(M.parse(listing or '', {}))
    end

    exec.run({ 'ps', '-e', '-o', 'pid=,ppid=' }, nil, function(ps)
      local apps = vim.tbl_map(function(app)
        return { name = app.name, family = family(ps or '', app.pid) }
      end, running)

      cb(M.parse(listing or '', apps))
    end)
  end)
end

---Runs a JDK tool and waits for it. Must run inside |java-tools.async| `run`.
---@param cmd string[]
---@return string|nil stdout Nil when the command failed.
---@return string|nil err
function M.run(cmd)
  local out, err = require('java-tools.core.async').await(exec.run, cmd, nil)

  return out, err
end

---Picks the JVM to inspect: `pid` when given, else the only one, else a choice. Must run inside
---|java-tools.async| `run`. Says so when no JVM runs.
---@param root string
---@param prompt string
---@param pid? integer
---@return integer|nil pid
function M.pick(root, prompt, pid)
  if pid then
    return pid
  end

  local jvms = require('java-tools.core.async').await(M.list, root)
  local jvm = require('java-tools.core.ui').pick_one(jvms, prompt, function(j)
    return j.label
  end, true)

  if not jvm and #jvms == 0 then
    require('java-tools.core.util').warn(
      'No running JVM found. Start the app with :Java run run, or start java yourself.'
    )
  end

  return jvm and jvm.pid
end

return M
