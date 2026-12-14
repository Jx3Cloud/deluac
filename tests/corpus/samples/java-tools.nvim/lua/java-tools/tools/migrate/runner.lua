---@mod java-tools.tools.migrate.runner running OpenRewrite through the build
---
---@brief [[
---Runs a recipe as a dry run through the project's own build, without touching its build
---files. Maven gets the OpenRewrite plugin by its full name on the command line. Gradle gets
---an init script in a temporary file that applies the plugin and the recipe artifacts. Both
---write a `rewrite.patch`, which is read back for review.
---
---The latest plugin and recipe versions come from Maven Central and the Gradle plugin
---portal, and are cached by those clients.
---@brief ]]

local central = require('java-tools.tools.maven.central')
local patch = require('java-tools.tools.migrate.patch')
local recipes = require('java-tools.tools.migrate.recipes')
local util = require('java-tools.core.util')
local version = require('java-tools.core.version')

local M = {}

M.MAVEN_PLUGIN = { group = 'org.openrewrite.maven', artifact = 'rewrite-maven-plugin' }
M.GRADLE_PLUGIN = 'org.openrewrite.rewrite'

local PATCH_DIR = {
  maven = { 'target', 'rewrite', 'rewrite.patch' },
  gradle = { 'build', 'reports', 'rewrite', 'rewrite.patch' },
}

---@class java-tools.migrate.Versions
---@field plugin string The OpenRewrite Maven or Gradle plugin.
---@field artifacts table<string, string> Version of each recipe artifact.

---The newest Gradle plugin whose OpenRewrite BOM Maven Central has. The plugin portal lists a
---release a little before Central carries the BOM it depends on, and that release cannot resolve.
---@param cb fun(version: string|nil)
local function gradle_plugin(cb)
  local id = M.GRADLE_PLUGIN
  local portal = require('java-tools.tools.gradle.portal')

  central.versions(id, portal.marker(id), function(plugins)
    central.versions('org.openrewrite', 'rewrite-bom', function(boms)
      local published = {}

      for _, v in ipairs(boms) do
        published[v] = true
      end

      local candidates = vim.tbl_filter(function(v)
        return not version.is_prerelease(v)
      end, plugins)

      local function try(i)
        local v = candidates[i]

        if not v or i > 5 then
          return cb(nil)
        end

        local pom = ('%sorg/openrewrite/plugin/%s/plugin-%s.pom'):format(central.PORTAL, v, v)

        util.http(pom, function(body)
          local bom = body and body:match('rewrite%-bom</artifactId>%s*<version>([^<]+)</version>')

          if bom and published[bom] then
            cb(v)
          else
            try(i + 1)
          end
        end)
      end

      try(1)
    end)
  end, central.PORTAL)
end

---Looks up the newest plugin and recipe artifact versions, all at once.
---@param p java-tools.Project
---@param recipe java-tools.migrate.Recipe
---@param cb fun(versions: java-tools.migrate.Versions|nil, err: string|nil)
function M.resolve(p, recipe, cb)
  local found = { artifacts = {} }
  local jobs = {}

  table.insert(jobs, function(done)
    local function set(v)
      found.plugin = v
      done()
    end

    if p.build == 'gradle' then
      gradle_plugin(set)
    else
      central.latest(M.MAVEN_PLUGIN.group, M.MAVEN_PLUGIN.artifact, set)
    end
  end)

  for _, artifact in ipairs(recipe.artifacts) do
    table.insert(jobs, function(done)
      central.latest(recipes.GROUP, artifact, function(v)
        found.artifacts[artifact] = v
        done()
      end)
    end)
  end

  central.parallel(jobs, 4, function()
    if not found.plugin then
      return cb(nil, 'Could not find the latest OpenRewrite plugin. Is the network up?')
    end

    for _, artifact in ipairs(recipe.artifacts) do
      if not found.artifacts[artifact] then
        return cb(nil, 'Could not find the latest ' .. artifact)
      end
    end

    cb(found)
  end)
end

---`group:artifact:version` of every recipe artifact.
---@param recipe java-tools.migrate.Recipe
---@param versions java-tools.migrate.Versions
---@return string[]
function M.coordinates(recipe, versions)
  return vim.tbl_map(function(artifact)
    return ('%s:%s:%s'):format(recipes.GROUP, artifact, versions.artifacts[artifact])
  end, recipe.artifacts)
end

---The Gradle init script: it adds the OpenRewrite plugin and the recipe artifacts to the
---root project from outside, so no build file changes.
---@param recipe java-tools.migrate.Recipe
---@param versions java-tools.migrate.Versions
---@return string
function M.gradle_script(recipe, versions)
  local deps = vim.tbl_map(function(c)
    return ('    rewrite("%s")'):format(c)
  end, M.coordinates(recipe, versions))

  return table.concat({
    'initscript {',
    '  repositories {',
    '    mavenCentral()',
    '    maven { url "https://plugins.gradle.org/m2" }',
    '  }',
    ('  dependencies { classpath("org.openrewrite:plugin:%s") }'):format(versions.plugin),
    '}',
    'rootProject {',
    '  plugins.apply(org.openrewrite.gradle.RewritePlugin)',
    '  dependencies {',
    table.concat(deps, '\n'),
    '  }',
    ('  rewrite { activeRecipe("%s") }'):format(recipe.recipe),
    '  afterEvaluate { if (repositories.isEmpty()) { repositories { mavenCentral() } } }',
    '}',
    '',
  }, '\n')
end

---The command that runs `recipe` as a dry run. Gradle's init script goes to a temporary
---file, returned so it can be deleted when the build ends.
---@param p java-tools.Project
---@param recipe java-tools.migrate.Recipe
---@param versions java-tools.migrate.Versions
---@return string[]|nil cmd, string|nil script
function M.command(p, recipe, versions)
  local cmd = vim.deepcopy(require('java-tools.core.project').build_cmd(p.root))

  if not cmd then
    return nil
  end

  if p.build == 'gradle' then
    local script = vim.fn.tempname() .. '.gradle'

    util.write_file(script, M.gradle_script(recipe, versions))
    vim.list_extend(cmd, { '--init-script', script, 'rewriteDryRun' })

    return cmd, script
  end

  local plugin = ('%s:%s:%s:dryRun'):format(M.MAVEN_PLUGIN.group, M.MAVEN_PLUGIN.artifact, versions.plugin)

  vim.list_extend(cmd, {
    plugin,
    '-Drewrite.recipeArtifactCoordinates=' .. table.concat(M.coordinates(recipe, versions), ','),
    '-Drewrite.activeRecipes=' .. recipe.recipe,
  })

  return cmd
end

---Where the dry run writes its patch: next to the root build file and each module's.
---@param p java-tools.Project
---@return { base: string, path: string }[]
function M.patch_paths(p)
  local out = {}
  local seen = {}

  local dirs = { p.root }

  -- Only build scripts mark a module. The wrapper's properties file and version catalogs do not.
  for _, f in ipairs(p.build_files) do
    local name = vim.fs.basename(f)

    if name == 'pom.xml' or name:match('^build%.gradle') then
      table.insert(dirs, vim.fs.dirname(f))
    end
  end

  for _, dir in ipairs(dirs) do
    if not seen[dir] then
      seen[dir] = true
      table.insert(out, { base = dir, path = vim.fs.joinpath(dir, unpack(PATCH_DIR[p.build])) })
    end
  end

  return out
end

---Every file the patches of a finished dry run change.
---@param p java-tools.Project
---@return java-tools.migrate.File[]
function M.read_patches(p)
  local files = {}

  for _, where in ipairs(M.patch_paths(p)) do
    local text = util.read_file(where.path)

    if text then
      vim.list_extend(files, patch.parse(text, where.base))
    end
  end

  return files
end

---Dry runs `recipe` in the terminal and calls back with the files it would change.
---@param p java-tools.Project
---@param recipe java-tools.migrate.Recipe
---@param versions java-tools.migrate.Versions
---@param cb fun(files: java-tools.migrate.File[]|nil, err: string|nil)
function M.dry_run(p, recipe, versions, cb)
  local cmd, script = M.command(p, recipe, versions)

  if not cmd then
    return cb(nil, 'No Maven or Gradle build to run')
  end

  -- A patch left by an earlier run would show up when this one finds nothing.
  for _, where in ipairs(M.patch_paths(p)) do
    vim.fn.delete(where.path)
  end

  require('java-tools.core.term').run(cmd, {
    cwd = p.root,
    title = 'OpenRewrite ' .. recipe.title,
    on_exit = function(code)
      if script then
        vim.fn.delete(script)
      end

      if code ~= 0 then
        return cb(nil, 'The OpenRewrite dry run failed. The build window has the output.')
      end

      cb(M.read_patches(p))
    end,
  })
end

return M
