---@mod java-tools.tools.new.java.gradle Gradle build files of a new project
---
---@brief [[
---`settings.gradle(.kts)` with the project name and its modules, `gradle/libs.versions.toml`
---for the versions, the `java-library` plugin for libraries and `application` with a main
---class for applications, `project(":lib")` dependencies, the Java release on the compile
---tasks and JUnit Platform for the tests.
---
---A single module keeps everything in its own build script. With several modules the shared
---part, the repositories, the release, JUnit and the test task, lives once in a precompiled
---script plugin in `buildSrc`, and each module applies it.
---@brief ]]

local M = {}

M.VERSION = '1.0.0-SNAPSHOT'

---Syntax that differs between the Kotlin and the Groovy DSL.
---@param kotlin boolean
local function dsl(kotlin)
  local q = kotlin and '"' or "'"

  return {
    q = function(s)
      return q .. s .. q
    end,
    -- `java-library` needs backticks in Kotlin, `application` does not.
    plugin = function(id)
      if not kotlin then
        return ('id %s%s%s'):format(q, id, q)
      end

      return id:find('-', 1, true) and ('`%s`'):format(id) or id
    end,
    call = function(fn, arg)
      return kotlin and ('%s(%s)'):format(fn, arg) or ('%s %s'):format(fn, arg)
    end,
  }
end

---The lines of a block: `name {`, the body indented, `}`.
---@param head string
---@param body string[]
---@return string[]
local function block(head, body)
  local out = { head .. ' {' }

  for _, line in ipairs(body) do
    table.insert(out, line == '' and '' or ('    ' .. line))
  end

  table.insert(out, '}')

  return out
end

---@param lines string[]
---@return string
local function text(lines)
  return table.concat(lines, '\n') .. '\n'
end

---The part every module shares: group, version, repositories, JUnit, release and the test task.
---@param spec java-tools.new.Spec
---@param d table
---@param kotlin boolean
---@param lookup boolean read the catalog by name, as a plugin in buildSrc has to
---@return string[]
local function shared(spec, d, kotlin, lookup)
  local lines = {
    'group = ' .. d.q(spec.group),
    'version = ' .. d.q(M.VERSION),
    '',
  }

  vim.list_extend(lines, block('repositories', { 'mavenCentral()' }))

  if lookup then
    vim.list_extend(lines, {
      '',
      kotlin and 'val libs = the<VersionCatalogsExtension>().named("libs")'
        or "def libs = extensions.getByType(VersionCatalogsExtension).named('libs')",
    })
  end

  local function lib(name)
    return lookup and ('libs.findLibrary(%s).get()'):format(d.q(name)) or ('libs.' .. name:gsub('-', '.'))
  end

  vim.list_extend(lines, { '' })
  vim.list_extend(
    lines,
    block('dependencies', {
      d.call('testImplementation', 'platform(' .. lib('junit-bom') .. ')'),
      d.call('testImplementation', lib('junit-jupiter')),
      d.call('testRuntimeOnly', lib('junit-platform-launcher')),
    })
  )

  vim.list_extend(lines, { '' })
  vim.list_extend(
    lines,
    block(kotlin and 'tasks.withType<JavaCompile>().configureEach' or 'tasks.withType(JavaCompile).configureEach', {
      ('options.release.set(%d)'):format(spec.java),
    })
  )

  vim.list_extend(lines, { '' })
  vim.list_extend(lines, block(kotlin and 'tasks.test' or "tasks.named('test')", { 'useJUnitPlatform()' }))

  return lines
end

---The `application` block of an application.
---@param m java-tools.new.Module
---@param d table
---@return string[]
local function application(m, d)
  return block('application', { d.call('mainClass.set', d.q(m.pkg .. '.' .. m.class)) })
end

---The script of a project with one module.
---@param spec java-tools.new.Spec
---@param d table
---@param kotlin boolean
---@return string
local function single(spec, d, kotlin)
  local m = spec.modules[1]
  local lines = block('plugins', { d.plugin(m.kind == 'app' and 'application' or 'java-library') })

  table.insert(lines, '')
  vim.list_extend(lines, shared(spec, d, kotlin, false))

  if m.kind == 'app' then
    table.insert(lines, '')
    vim.list_extend(lines, application(m, d))
  end

  return text(lines)
end

---The script of a module of a project with several.
---@param m java-tools.new.Module
---@param d table
---@return string
local function module_script(m, d)
  local lines = block('plugins', {
    d.plugin(m.kind == 'app' and 'application' or 'java-library'),
    d.call('id', d.q('java-conventions')),
  })

  if #m.deps > 0 then
    local deps = vim.tbl_map(function(dep)
      return d.call('implementation', ('project(%s)'):format(d.q(':' .. dep.name)))
    end, m.deps)

    vim.list_extend(lines, { '' })
    vim.list_extend(lines, block('dependencies', deps))
  end

  if m.kind == 'app' then
    table.insert(lines, '')
    vim.list_extend(lines, application(m, d))
  end

  return text(lines)
end

---The version catalog.
---@param versions table<string, string>
---@return string
local function catalog(versions)
  return text {
    '[versions]',
    'junit = "' .. versions.junit .. '"',
    '',
    '[libraries]',
    'junit-bom = { module = "org.junit:junit-bom", version.ref = "junit" }',
    'junit-jupiter = { module = "org.junit.jupiter:junit-jupiter" }',
    'junit-platform-launcher = { module = "org.junit.platform:junit-platform-launcher" }',
  }
end

---Every Gradle build file of the project, by path from the project folder.
---@param spec java-tools.new.Spec
---@param versions table<string, string>
---@return table<string, string>
function M.files(spec, versions)
  local kotlin = spec.tool == 'gradle-kotlin'
  local d = dsl(kotlin)
  local ext = kotlin and '.gradle.kts' or '.gradle'
  local names = vim.tbl_map(function(m)
    return d.q(m.dir)
  end, spec.modules)

  local settings = { 'rootProject.name = ' .. d.q(spec.name) }

  if not spec.single then
    vim.list_extend(settings, { '', ('include(%s)'):format(table.concat(names, ', ')) })
  end

  local out = {
    ['settings' .. ext] = text(settings),
    ['gradle/libs.versions.toml'] = catalog(versions),
  }

  if spec.single then
    out['build' .. ext] = single(spec, d, kotlin)

    return out
  end

  local dir = kotlin and 'buildSrc/src/main/kotlin/' or 'buildSrc/src/main/groovy/'
  local plugin_lines = block('plugins', { d.plugin(kotlin and 'kotlin-dsl' or 'groovy-gradle-plugin') })

  out['buildSrc/build' .. ext] = text(kotlin and vim.list_extend(plugin_lines, {
    '',
    unpack(block('repositories', { 'mavenCentral()' })),
  }) or plugin_lines)

  local conv = block('plugins', { d.plugin('java') })
  table.insert(conv, '')
  vim.list_extend(conv, shared(spec, d, kotlin, true))
  out[dir .. 'java-conventions' .. ext] = text(conv)

  for _, m in ipairs(spec.modules) do
    out[m.dir .. '/build' .. ext] = module_script(m, d)
  end

  return out
end

return M
