---@mod java-tools.tools.maven.actions.settings Maven settings
---
---@brief [[
---The settings of a project (active profiles, offline mode, skipping tests, history of
---goals) and the base command line that applies them.
---@brief ]]

local async = require('java-tools.core.async')
local project = require('java-tools.core.project')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local edit = require('java-tools.tools.maven.edit')
local pom = require('java-tools.tools.maven.pom')
local store = require('java-tools.tools.maven.actions.store')

local M = {}

M.save_settings = store.save

---Settings of a project root.
---@param root string
---@return { offline: boolean, skip_tests: boolean, profiles: string[], history: string[] }
M.settings = store.settings

---The Maven project of the current buffer, or an error message.
---@param buf? integer
---@return java-tools.Project|nil
M.current = store.current

---Base command with the project's flags.
---@param p java-tools.Project
---@param batch? boolean plain output for parsing
---@return string[]
function M.base(p, batch)
  local s = M.settings(p.root)
  local cmd = project.build_cmd(p.root) or {}

  if batch then
    vim.list_extend(cmd, { '-B', '-ntp' })
  end

  if s.offline then
    table.insert(cmd, '-o')
  end

  if #s.profiles > 0 then
    table.insert(cmd, '-P' .. table.concat(s.profiles, ','))
  end

  return cmd
end

function M.toggle_offline()
  store.toggle('offline', 'Maven offline mode')
end

function M.toggle_skip_tests()
  store.toggle('skip_tests', 'Skip tests')
end

---Every profile in the build files of a project.
---@param p java-tools.Project
---@return { id: string, active_by_default: boolean }[]
function M.profiles_of(p)
  local out, seen = {}, {}

  for _, f in ipairs(p.build_files) do
    if vim.fs.basename(f) == 'pom.xml' then
      for _, prof in ipairs(pom.read(edit.text(f)).profiles) do
        if not seen[prof.id] then
          seen[prof.id] = true
          table.insert(out, prof)
        end
      end
    end
  end

  return out
end

function M.profiles()
  local p = M.current()

  if not p then
    return
  end

  local all = M.profiles_of(p)

  if #all == 0 then
    util.notify('This project has no profiles')
    return
  end

  async.run(function()
    local s = M.settings(p.root)
    local picked = ui.pick_many(all, 'Active Maven profiles', function(x)
      return x.id .. (x.active_by_default and '  (active by default)' or '')
    end, function(x)
      return vim.list_contains(s.profiles, x.id)
    end)

    if picked then
      s.profiles = vim.tbl_map(function(x)
        return x.id
      end, picked)
      store.save()
      util.notify('Profiles: ' .. (#s.profiles > 0 and table.concat(s.profiles, ', ') or 'none'))
    end
  end)
end

return M
