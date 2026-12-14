---@mod java-tools.tools.maven.modules multi-module builds
---
---@brief [[
---Which module a file belongs to, the poms above it, and which of them manages a
---dependency's version. Goals run in the module of the current buffer, and new
---dependencies go to its pom, with the version kept in the parent when the parent
---manages versions.
---@brief ]]

local edit = require('java-tools.tools.maven.edit')
local pom = require('java-tools.tools.maven.pom')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.maven.Module
---@field pom string path to its pom.xml
---@field rel string path relative to the root, '' for the root itself
---@field a string|nil artifactId

---The module a path belongs to: the nearest folder with a pom.xml inside the build.
---@param p java-tools.Project
---@param path string
---@return java-tools.maven.Module
function M.of(p, path)
  local dir = path ~= '' and vim.fs.root(path, { 'pom.xml' }) or nil

  if not dir or not vim.startswith(dir .. '/', p.root .. '/') then
    dir = p.root
  end

  local file = vim.fs.joinpath(dir, 'pom.xml')

  return { pom = file, rel = dir == p.root and '' or dir:sub(#p.root + 2), a = pom.read(edit.text(file)).a }
end

---Every module of the build, root first.
---@param p java-tools.Project
---@return java-tools.maven.Module[]
function M.all(p)
  local out = {}

  for _, f in ipairs(p.build_files) do
    if vim.fs.basename(f) == 'pom.xml' then
      table.insert(out, M.of(p, f))
    end
  end

  return out
end

---The poms above a module's pom, nearest first, up to the root.
---@param p java-tools.Project
---@param file string
---@return string[]
function M.ancestors(p, file)
  local out = {}
  local dir = vim.fs.dirname(vim.fs.dirname(file))

  while vim.startswith(dir .. '/', p.root .. '/') do
    local candidate = vim.fs.joinpath(dir, 'pom.xml')

    if util.exists(candidate) then
      table.insert(out, candidate)
    end

    if dir == p.root then
      break
    end

    dir = vim.fs.dirname(dir)
  end

  return out
end

---The ancestor pom that manages a coordinate's version, if any.
---@param p java-tools.Project
---@param file string the module's pom
---@param g string
---@param a string
---@return string|nil
function M.managed_above(p, file, g, a)
  for _, parent in ipairs(M.ancestors(p, file)) do
    for _, d in ipairs(pom.read(edit.text(parent)).deps) do
      if d.managed and d.g == g and d.a == a then
        return parent
      end
    end
  end
end

---The nearest ancestor that already manages versions, the root otherwise.
---@param p java-tools.Project
---@param file string
---@return string|nil
function M.version_home(p, file)
  local list = M.ancestors(p, file)

  for _, parent in ipairs(list) do
    if pom.find(pom.read(edit.text(parent)).project, 'dependencyManagement') then
      return parent
    end
  end

  return list[#list]
end

---Adds a sibling module as a dependency of the current buffer's module.
function M.add_module_dependency()
  local actions = require('java-tools.tools.maven.actions')
  local p = actions.current()

  if not p then
    return
  end

  local here = M.of(p, vim.api.nvim_buf_get_name(0))
  local info = pom.read(edit.text(here.pom))
  local choices = {}

  for _, m in ipairs(M.all(p)) do
    local mi = pom.read(edit.text(m.pom))
    local is_jar = mi.packaging ~= 'pom'

    if m.pom ~= here.pom and is_jar and mi.a and not pom.find_dep(info, mi.g or info.g, mi.a) then
      table.insert(choices, { module = m, g = mi.g or info.g, a = mi.a })
    end
  end

  if #choices == 0 then
    util.notify('Every other module is a dependency of ' .. (here.a or here.rel) .. ' already')
    return
  end

  vim.ui.select(choices, {
    prompt = 'Module for ' .. (here.a or 'this module') .. ' to depend on',
    format_item = function(c)
      return c.a .. '  (' .. c.module.rel .. ')'
    end,
  }, function(c)
    if not c then
      return
    end

    local e, why = pom.add_dependency(edit.text(here.pom), { g = c.g, a = c.a, v = '${project.version}' })

    if not e then
      util.warn(why or 'Could not add the module')
    elseif edit.apply(here.pom, { e }) then
      util.notify(('%s now depends on %s'):format(here.a or here.rel, c.a))
    end
  end)
end

return M
