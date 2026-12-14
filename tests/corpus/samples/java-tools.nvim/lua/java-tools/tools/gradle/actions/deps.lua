---@mod java-tools.tools.gradle.actions.deps Gradle dependencies
---
---@brief [[
---Adding dependencies from Maven Central to a build script or the version catalog,
---removing them, depending on another project of the build and reloading scripts.
---@brief ]]

local async = require('java-tools.core.async')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local artifact = require('java-tools.tools.maven.artifact')
local build = require('java-tools.tools.gradle.build')
local central = require('java-tools.tools.maven.central')
local edit = require('java-tools.tools.maven.edit')
local pom = require('java-tools.tools.maven.pom')
local scripts = require('java-tools.tools.gradle.script')
local settings = require('java-tools.tools.gradle.actions.settings')
local toml = require('java-tools.tools.gradle.toml')

local M = {}

---Configuration to offer first for each kind of artifact.
local DEFAULT_CONF = {
  test = 'testImplementation',
  processor = 'compileOnly',
  runtime = 'runtimeOnly',
}

M.CONFS = {
  'implementation',
  'runtimeOnly',
  'testImplementation',
  'compileOnly',
  'api',
  'annotationProcessor',
  'testRuntimeOnly',
  'developmentOnly',
}

---The build script to edit: the module of the current buffer, or the root one.
---@param p java-tools.Project
---@return string|nil
function M.script_for_buffer(p)
  local path = vim.api.nvim_buf_get_name(0)
  local base = vim.fs.basename(path)

  if base == 'build.gradle' or base == 'build.gradle.kts' then
    return path
  end

  local dir = path ~= '' and vim.fs.root(path, { 'build.gradle', 'build.gradle.kts' }) or p.root

  for _, name in ipairs { 'build.gradle.kts', 'build.gradle' } do
    local f = vim.fs.joinpath(dir or p.root, name)

    if util.exists(f) then
      return f
    end
  end

  for _, name in ipairs { 'build.gradle.kts', 'build.gradle' } do
    local f = vim.fs.joinpath(p.root, name)

    if util.exists(f) then
      return f
    end
  end
end

---The catalog a new dependency goes to: `libs` by default, the only one when there is
---just one, and the user's pick when the build has several and none is `libs`.
---@param p java-tools.Project
---@return java-tools.catalog.Ref|nil ref, boolean picked false when the user cancelled
local function catalog_for(p)
  local refs = toml.files(p.root)

  if #refs <= 1 then
    return refs[1], true
  end

  local names = vim.tbl_map(function(ref)
    return ref.name
  end, refs)

  local choices = vim.list_contains(names, 'libs') and artifact.with_default('libs', names) or names
  local name = ui.pick_one(choices, 'Version catalog')

  for _, ref in ipairs(refs) do
    if ref.name == name then
      return ref, true
    end
  end

  return nil, false
end

---Whether a platform manages versions: the Spring dependency-management plugin or a platform().
---@param p java-tools.Project
---@param g string
---@param a string
---@return boolean
function M.is_managed(p, g, a)
  local text = p.text

  if not p.spring_boot then
    return false
  end

  local spring_dm = text:find('io.spring.dependency-management', 1, true)
    or text:find('platform(', 1, true)
    or text:find('enforcedPlatform(', 1, true)

  if not spring_dm then
    return false
  end

  local managed = async.await(central.boot_managed, p.spring_boot)

  return central.is_managed(managed, g, a)
end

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

    local script = M.script_for_buffer(p)

    if not script then
      util.error('No build.gradle found')
      return
    end

    local default = DEFAULT_CONF[artifact.kind(art.a)] or 'implementation'
    local conf = ui.pick_one(artifact.with_default(default, M.CONFS), 'Configuration')

    if not conf then
      return
    end

    local version = art.v

    if M.is_managed(p, art.g, art.a) then
      version = nil
    end

    local kotlin = script:match('%.kts$') ~= nil
    local catalog, picked = catalog_for(p)

    if not picked then
      return
    end

    if catalog then
      local edits, key = toml.catalog_add(edit.lines(catalog.path), art.g, art.a, version)
      local accessor = toml.accessor(key, catalog.name)

      if #edits > 0 then
        edit.apply(catalog.path, edits, { reload = false })
      end

      local e, why = build.add(edit.lines(script), kotlin, conf, accessor, true)

      if not e then
        util.warn(why or 'Could not add the dependency')
        return
      end

      edit.apply(script, { e })
      util.notify(
        ('Added %s (%s:%s) to the catalog and %s. Gradle is syncing.'):format(
          accessor,
          art.g,
          art.a,
          vim.fs.basename(script)
        )
      )
    else
      local notation = art.g .. ':' .. art.a .. (version and (':' .. version) or '')
      local e, why = build.add(edit.lines(script), kotlin, conf, notation)

      if not e then
        util.warn(why or 'Could not add the dependency')
        return
      end

      -- Lombok needs the annotation processor too.
      local edits = { e }

      if art.a == 'lombok' and conf == 'compileOnly' then
        local lines = pom.apply(edit.lines(script), e)
        local e2 = build.add(lines, kotlin, 'annotationProcessor', notation)

        if e2 then
          edits = {}
          edit.apply(script, { e }, { reload = false })
          table.insert(edits, e2)
        end
      end

      edit.apply(script, edits)
      util.notify(('Added %s %s. jdtls is syncing Gradle.'):format(conf, notation))
    end
  end)
end

function M.remove()
  local p = settings.current()

  if not p then
    return
  end

  async.run(function()
    local script = M.script_for_buffer(p)

    if not script then
      return
    end

    local deps = build.deps(edit.lines(script))
    local picked = ui.pick_many(deps, 'Remove dependencies', function(d)
      return d.conf .. ' ' .. (d.alias or (d.g .. ':' .. d.a .. (d.v and (':' .. d.v) or '')))
    end, function()
      return false
    end)

    if not picked or #picked == 0 then
      return
    end

    edit.apply(script, vim.tbl_map(build.remove, picked))
    util.notify(('Removed %d dependenc%s'):format(#picked, #picked == 1 and 'y' or 'ies'))
  end)
end

---Adds another project of the build as a dependency of the current buffer's project.
function M.module()
  local p = settings.current()

  if not p then
    return
  end

  local file = M.script_for_buffer(p)
  local here = scripts.project_of(p.root, file)
  local present = {}

  for _, d in ipairs(build.deps(edit.lines(file))) do
    if d.project then
      present[d.project] = true
    end
  end

  -- A project that already depends on this one would make a cycle.
  local function depends_on_here(path)
    for _, name in ipairs { 'build.gradle.kts', 'build.gradle' } do
      local script = vim.fs.joinpath(scripts.dir_of(p.root, path), name)

      if util.exists(script) then
        for _, d in ipairs(build.deps(edit.lines(script))) do
          if d.project == here then
            return true
          end
        end
      end
    end

    return false
  end

  local choices = vim.tbl_filter(function(path)
    return path ~= here and not present[path] and not depends_on_here(path)
  end, scripts.settings(p.root).projects)

  if #choices == 0 then
    util.notify('No other project of the build to add')
    return
  end

  vim.ui.select(
    choices,
    { prompt = 'Project for ' .. (here ~= '' and here or 'the root') .. ' to depend on' },
    function(path)
      if not path then
        return
      end

      local kotlin = file:match('%.kts$') ~= nil
      local notation = kotlin and ('project("' .. path .. '")') or ("project('" .. path .. "')")
      local e = build.add(edit.lines(file), kotlin, 'implementation', notation, true)

      if e and edit.apply(file, { e }) then
        util.notify(('%s now depends on %s'):format(here ~= '' and here or 'the root project', path))
      end
    end
  )
end

function M.reload()
  local p = settings.current()

  if p then
    local script = M.script_for_buffer(p)

    if script then
      edit.reload(script)
    end

    edit.reload_all()
  end
end

return M
