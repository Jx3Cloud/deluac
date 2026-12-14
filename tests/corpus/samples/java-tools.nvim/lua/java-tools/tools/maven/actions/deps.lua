---@mod java-tools.tools.maven.actions.deps Maven dependencies
---
---@brief [[
---Adding dependencies from Maven Central, removing them and reloading the poms.
---@brief ]]

local async = require('java-tools.core.async')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local artifact = require('java-tools.tools.maven.artifact')
local central = require('java-tools.tools.maven.central')
local edit = require('java-tools.tools.maven.edit')
local pom = require('java-tools.tools.maven.pom')
local settings = require('java-tools.tools.maven.actions.settings')

local M = {}

---Scope to offer first for each kind of artifact.
local DEFAULT_SCOPE = { test = 'test', runtime = 'runtime' }

M.SCOPES = { 'compile', 'runtime', 'test', 'provided', 'optional (compile)' }

---The pom.xml to edit: the one of the current buffer's module, or the root one.
---@param p java-tools.Project
---@return string
function M.pom_for_buffer(p)
  return require('java-tools.tools.maven.modules').of(p, vim.api.nvim_buf_get_name(0)).pom
end

---Whether the pom manages a coordinate already: Spring Boot parent or BOM, or its own
---dependencyManagement.
---@param info java-tools.pom.Info
---@param p java-tools.Project
---@param g string
---@param a string
---@return boolean
function M.is_managed(info, p, g, a)
  for _, d in ipairs(info.deps) do
    if d.managed and d.g == g and (d.a == a or d.scope == 'import') then
      return true
    end
  end

  if p.spring_boot then
    local managed = async.await(central.boot_managed, p.spring_boot)
    return central.is_managed(managed, g, a)
  end

  return false
end

---Adds a dependency picked from Maven Central.
---@param args string[] search words
function M.add(args)
  local p = settings.current()

  if not p then
    return
  end

  async.run(function()
    local art = central.pick(table.concat(args, ' '))

    if not art then
      return
    end

    local file = M.pom_for_buffer(p)
    local text = edit.text(file)
    local info = pom.read(text)

    if pom.find_dep(info, art.g, art.a) then
      util.notify(art.g .. ':' .. art.a .. ' is already in ' .. vim.fn.fnamemodify(file, ':~:.'))
      return
    end

    local default_scope = DEFAULT_SCOPE[artifact.kind(art.a)] or 'compile'
    local scope = ui.pick_one(artifact.with_default(default_scope, M.SCOPES), 'Scope')

    if not scope then
      return
    end

    local dep = { g = art.g, a = art.a, v = art.v, scope = scope }

    if scope == 'optional (compile)' then
      dep.scope = nil
      dep.optional = true
    end

    local modules = require('java-tools.tools.maven.modules')
    local managed_above = modules.managed_above(p, file, art.g, art.a)
    local version_note = ' (version from the BOM)'

    if managed_above then
      dep.v = nil
      version_note = ' (version managed in ' .. vim.fn.fnamemodify(managed_above, ':~:.') .. ')'
    elseif M.is_managed(info, p, art.g, art.a) then
      dep.v = nil
    else
      -- In a module, the version can live in the parent instead.
      local home = modules.version_home(p, file)

      if home then
        local here = vim.fn.fnamemodify(file, ':~:.')
        local there = vim.fn.fnamemodify(home, ':~:.')
        local choice = ui.pick_one(
          { 'Version in ' .. here, "Manage the version in the parent's dependencyManagement (" .. there .. ')' },
          'Where should ' .. art.a .. ' ' .. art.v .. ' live?'
        )

        if not choice then
          return
        end

        if choice:find('parent', 1, true) then
          local me = pom.add_managed(edit.text(home), { g = art.g, a = art.a, v = art.v })

          if me and edit.apply(home, { me }) then
            dep.v = nil
            version_note = (' (%s managed in %s)'):format(art.v, there)
            text = edit.text(file)
          end
        end
      end
    end

    local e, why = pom.add_dependency(text, dep)

    if not e then
      util.warn(why or 'Could not add the dependency')
      return
    end

    if edit.apply(file, { e }) then
      util.notify(
        ('Added %s:%s%s. jdtls is downloading it and recompiling.'):format(
          art.g,
          art.a,
          dep.v and (':' .. dep.v) or version_note
        )
      )
    end
  end)
end

function M.remove()
  local p = settings.current()

  if not p then
    return
  end

  async.run(function()
    local file = M.pom_for_buffer(p)
    local text = edit.text(file)
    local deps = vim.tbl_filter(function(d)
      return not d.managed
    end, pom.read(text).deps)
    local picked = ui.pick_many(deps, 'Remove dependencies', function(d)
      return d.g .. ':' .. d.a .. (d.scope and (' (' .. d.scope .. ')') or '')
    end, function()
      return false
    end)

    if not picked or #picked == 0 then
      return
    end

    local edits = {}

    for _, d in ipairs(picked) do
      table.insert(edits, pom.remove_dependency(text, d.g, d.a))
    end

    edit.apply(file, edits)
    util.notify(('Removed %d dependenc%s'):format(#picked, #picked == 1 and 'y' or 'ies'))
  end)
end

function M.reload()
  local p = settings.current()

  if not p then
    return
  end

  edit.reload(M.pom_for_buffer(p))
  edit.reload_all()
end

return M
