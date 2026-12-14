---@mod java-tools.core.wrapper updating a build wrapper
---
---@brief [[
---What the Gradle and Maven wrapper actions have in common. It shows the version the
---project's wrapper has and the latest release, takes the version from the command
---line or a picker, warns when that version cannot work here, and runs the tool's
---own wrapper command in the build terminal.
---
---A warning is not a refusal: it says what is wrong and asks before going on.
---@brief ]]

local async = require('java-tools.core.async')
local term = require('java-tools.core.term')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.wrapper.Spec
---@field name string `Gradle` or `Maven`
---@field root string
---@field current string|nil version of the wrapper in the project
---@field latest fun(cb: fun(version: string|nil))
---@field warnings fun(version: string): string[] reasons the version is a bad choice
---@field command fun(version: string): string[]

---Whether text looks like a release version: `8.14`, `3.9.9`, `9.0.0-rc-1`.
---@param version string
---@return boolean
function M.valid(version)
  return version:match('^%d+%.%d+[%w%.%-]*$') ~= nil
end

---The line that tells where the wrapper stands.
---@param name string
---@param current string|nil
---@param latest string|nil
---@return string
function M.summary(name, current, latest)
  return ('%s wrapper: %s, latest release %s'):format(
    name,
    current and ('current ' .. current) or 'none in this project yet',
    latest or 'unknown (offline?)'
  )
end

---Asks which version to put in the wrapper.
---@param latest string|nil
---@return string|nil
local function choose(latest)
  local items = {}

  if latest then
    table.insert(items, { label = 'Latest release ' .. latest, version = latest })
  end

  table.insert(items, { label = 'Type a version…' })

  local picked = ui.pick_one(items, 'Wrapper version', function(it)
    return it.label
  end)

  return picked and (picked.version or ui.input('Version'))
end

---Updates the wrapper to a version from `args[1]`, or the one the user picks.
---@param spec java-tools.wrapper.Spec
---@param args string[]
function M.run(spec, args)
  async.run(function()
    local latest = async.await(spec.latest)
    util.notify(M.summary(spec.name, spec.current, latest))

    local version = args[1] or choose(latest)

    if not version then
      return
    end

    if not M.valid(version) then
      return util.error(('%s is not a %s version'):format(version, spec.name))
    end

    local warnings = spec.warnings(version)

    if #warnings > 0 then
      util.warn(table.concat(warnings, '\n'))

      if not ui.confirm(('Update the %s wrapper to %s anyway?'):format(spec.name, version)) then
        return
      end
    end

    term.run(spec.command(version), {
      cwd = spec.root,
      title = ('%s wrapper %s'):format(spec.name:lower(), version),
      on_exit = function()
        require('java-tools.core.project').clear()
      end,
    })
  end)
end

return M
