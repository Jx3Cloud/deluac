---@mod java-tools.tools.jvm.target the JVM an action works on
---
---@brief [[
---Picks the JVM, and finds the `jcmd` and the Java version of the project's JDK that the
---commands are built for.
---@brief ]]

local commands = require('java-tools.tools.jvm.commands')
local jvms = require('java-tools.core.jvms')

local M = {}

---@class java-tools.jvm.Target
---@field root string
---@field pid integer
---@field jcmd string
---@field major integer|nil Java of the JVM itself, the project's when `VM.version` can't tell.
---@field update integer|nil Update of Java 8.

---Picks the JVM of the run tool or one of `jcmd -l`, and asks it for its Java version. Must run
---inside |java-tools.async| `run`.
---@param prompt string
---@return java-tools.jvm.Target|nil
function M.pick(prompt)
  local root = require('java-tools.core.project').root_of(0)
  local pid = jvms.pick(root, prompt)

  if not pid then
    return nil
  end

  local jcmd = jvms.jcmd(root)
  local out = jvms.run(commands.vm_version(jcmd, pid))
  local major, update = commands.parse_version(out or '')

  return { root = root, pid = pid, jcmd = jcmd, major = major or jvms.major(root), update = major and update or nil }
end

---The files in `<root>/.java-tools/<kind>` with an extension, newest first.
---@param root string
---@param kind 'jfr'|'dumps'
---@param ext string
---@return string[]
function M.files(root, kind, ext)
  local dir = vim.fs.joinpath(root, '.java-tools', kind)
  local out = {}

  for name, type in vim.fs.dir(dir) do
    if type == 'file' and vim.endswith(name, '.' .. ext) then
      table.insert(out, vim.fs.joinpath(dir, name))
    end
  end

  table.sort(out, function(a, b)
    return a > b
  end)

  return out
end

return M
