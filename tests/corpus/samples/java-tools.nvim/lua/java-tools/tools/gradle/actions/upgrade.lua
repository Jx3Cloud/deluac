---@mod java-tools.tools.gradle.actions.upgrade Gradle upgrades
---
---@brief [[
---Finds dependencies with a newer release on Maven Central, in build scripts, version
---variables and the version catalog, and bumps the ones the user picks.
---@brief ]]

local build = require('java-tools.tools.gradle.build')
local edit = require('java-tools.tools.maven.edit')
local scripts = require('java-tools.tools.gradle.script')
local settings = require('java-tools.tools.gradle.actions.settings')
local toml = require('java-tools.tools.gradle.toml')
local upgrades = require('java-tools.tools.maven.upgrades')

local M = {}

---@class java-tools.GradleUpgrade
---@field file string
---@field g string
---@field a string
---@field current string
---@field latest string
---@field dep? java-tools.gradle.Dep
---@field lib? java-tools.catalog.Library

---@param p java-tools.Project
---@param cb fun(upgrades: java-tools.GradleUpgrade[])
function M.find_upgrades(p, cb)
  local candidates = {}

  for _, f in ipairs(p.build_files) do
    local base = vim.fs.basename(f)

    if base == 'build.gradle' or base == 'build.gradle.kts' then
      local vars = scripts.variables(f, p.root)

      for _, d in ipairs(build.deps(edit.lines(f))) do
        if d.g and d.v and not d.v:find('$', 1, true) then
          table.insert(candidates, { file = f, g = d.g, a = d.a, current = d.v, dep = d })
        elseif d.g and d.v then
          -- `$slf4jVersion` and friends: the upgrade changes the variable's definition.
          local var = scripts.variable_of(d.v, vars)

          if var then
            table.insert(candidates, { file = var.file, g = d.g, a = d.a, current = var.value, var = var })
          end
        end
      end
    end
  end

  for _, ref in ipairs(toml.files(p.root)) do
    local cat = toml.catalog(edit.lines(ref.path))

    for _, l in ipairs(cat.libraries) do
      local v = l.v or (l.ref and cat.versions[l.ref] and cat.versions[l.ref].value)

      if v then
        table.insert(candidates, { file = ref.path, g = l.g, a = l.a, current = v, lib = l })
      end
    end
  end

  upgrades.newer(candidates, function(c)
    return c.g, c.a
  end, cb)
end

---@param picked java-tools.GradleUpgrade[]
function M.apply_upgrades(picked)
  for file, list in pairs(upgrades.by_file(picked)) do
    local lines = edit.lines(file)
    local edits, seen_rows = {}, {}

    for _, u in ipairs(list) do
      local e = u.dep and build.set_version(u.dep, u.latest)
        or (u.var and scripts.set_variable(u.var, u.latest))
        or (u.lib and toml.catalog_set_version(lines, u.lib, u.latest))

      if e and not seen_rows[e.row] then
        seen_rows[e.row] = true
        table.insert(edits, e)
      end
    end

    edit.apply(file, edits)
  end
end

function M.upgrade()
  local p = settings.current()

  if not p then
    return
  end

  upgrades.review(function(cb)
    M.find_upgrades(p, cb)
  end, function(u)
    return ('%s:%s  %s → %s%s'):format(u.g, u.a, u.current, u.latest, u.lib and '  (catalog)' or '')
  end, M.apply_upgrades, 'jdtls is syncing Gradle.')
end

return M
