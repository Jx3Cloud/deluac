---@mod java-tools.tools.new.java.maven Maven build files of a new project
---
---@brief [[
---A single module is one `pom.xml`. Several modules get a parent pom with the modules, the
---properties for the Java release and the plugin versions, a `dependencyManagement` with
---the JUnit BOM and the project's own modules, and the plugin versions in `pluginManagement`.
---Each module's pom then only names its parent and the libraries it uses. An application sets
---the main class of the exec plugin so `mvn exec:java` runs it.
---@brief ]]

local M = {}

M.VERSION = '1.0.0-SNAPSHOT'

-- An XML node is { tag, text } or { tag, { children } }; an empty string is a blank line.
local function render(nodes, depth, out)
  local pad = ('    '):rep(depth)

  for _, node in ipairs(nodes) do
    if node == '' then
      table.insert(out, '')
    elseif type(node[2]) == 'table' then
      table.insert(out, ('%s<%s>'):format(pad, node[1]))
      render(node[2], depth + 1, out)
      table.insert(out, ('%s</%s>'):format(pad, node[1]))
    else
      table.insert(out, ('%s<%s>%s</%s>'):format(pad, node[1], node[2], node[1]))
    end
  end
end

---The text of a pom from the nodes under `<project>`.
---@param nodes table[]
---@return string
local function pom(nodes)
  local out = {
    '<?xml version="1.0" encoding="UTF-8"?>',
    '<project xmlns="http://maven.apache.org/POM/4.0.0"',
    '         xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"',
    '         xsi:schemaLocation="http://maven.apache.org/POM/4.0.0 https://maven.apache.org/xsd/maven-4.0.0.xsd">',
  }

  render(nodes, 1, out)
  table.insert(out, '</project>')

  return table.concat(out, '\n') .. '\n'
end

---@param g string
---@param a string
---@param v? string
---@param extra? table[] more children, such as the scope
---@return table
local function dependency(g, a, v, extra)
  local children = { { 'groupId', g }, { 'artifactId', a } }

  if v then
    table.insert(children, { 'version', v })
  end

  vim.list_extend(children, extra or {})

  return { 'dependency', children }
end

---@param g string
---@param a string
---@param version_prop? string name of the property that holds the version
---@param config? table[]
---@return table
local function plugin(g, a, version_prop, config)
  local children = { { 'groupId', g }, { 'artifactId', a } }

  if version_prop then
    table.insert(children, { 'version', '${' .. version_prop .. '}' })
  end

  if config then
    table.insert(children, { 'configuration', config })
  end

  return { 'plugin', children }
end

local COMPILER = { 'org.apache.maven.plugins', 'maven-compiler-plugin', 'maven-compiler-plugin.version' }
local SUREFIRE = { 'org.apache.maven.plugins', 'maven-surefire-plugin', 'maven-surefire-plugin.version' }
local EXEC = { 'org.codehaus.mojo', 'exec-maven-plugin', 'exec-maven-plugin.version' }

---The compiler and Surefire plugins, and the exec plugin when there is a main class.
---@param named boolean whether to name the versions, as a single pom does
---@param exec_config? table[] its configuration, empty to name the plugin only
---@return table[]
local function plugin_list(named, exec_config)
  local function one(p, config)
    return plugin(p[1], p[2], named and p[3] or nil, config)
  end

  local list = { one(COMPILER), one(SUREFIRE) }

  if exec_config then
    table.insert(list, one(EXEC, #exec_config > 0 and exec_config or nil))
  end

  return list
end

---@param spec java-tools.new.Spec
---@param versions table<string, string>
---@param extra? table[]
---@return table
local function properties(spec, versions, extra)
  local children = {
    { 'project.build.sourceEncoding', 'UTF-8' },
    { 'maven.compiler.release', tostring(spec.java) },
    { 'junit.version', versions.junit },
    { 'maven-compiler-plugin.version', versions.compiler },
    { 'maven-surefire-plugin.version', versions.surefire },
  }

  if versions.exec then
    table.insert(children, { 'exec-maven-plugin.version', versions.exec })
  end

  vim.list_extend(children, extra or {})

  return { 'properties', children }
end

local JUNIT_BOM = dependency('org.junit', 'junit-bom', '${junit.version}', { { 'type', 'pom' }, { 'scope', 'import' } })
local JUNIT_TEST = dependency('org.junit.jupiter', 'junit-jupiter', nil, { { 'scope', 'test' } })

---@param m java-tools.new.Module
---@return table[]
local function main_class(m)
  return { { 'mainClass', m.pkg .. '.' .. m.class } }
end

---The pom of a project with one module.
---@param spec java-tools.new.Spec
---@param versions table<string, string>
---@return string
local function single(spec, versions)
  local m = spec.modules[1]

  return pom {
    { 'modelVersion', '4.0.0' },
    '',
    { 'groupId', spec.group },
    { 'artifactId', m.name },
    { 'version', M.VERSION },
    { 'name', m.name },
    '',
    properties(spec, versions),
    '',
    { 'dependencyManagement', { { 'dependencies', { JUNIT_BOM } } } },
    '',
    { 'dependencies', { JUNIT_TEST } },
    '',
    { 'build', { { 'plugins', plugin_list(true, m.kind == 'app' and main_class(m) or nil) } } },
  }
end

---The parent pom of a project with several modules.
---@param spec java-tools.new.Spec
---@param versions table<string, string>
---@return string
local function parent(spec, versions)
  local mods, managed, has_app = {}, { JUNIT_BOM }, false

  for _, m in ipairs(spec.modules) do
    table.insert(mods, { 'module', m.dir })
    has_app = has_app or m.kind == 'app'

    if m.kind == 'lib' then
      table.insert(managed, dependency(spec.group, m.name, '${project.version}'))
    end
  end

  -- exec:java runs on every module a build selects, so it is off except where an application turns it on.
  local extra = has_app and { { 'exec.skip', 'true' } } or nil

  return pom {
    { 'modelVersion', '4.0.0' },
    '',
    { 'groupId', spec.group },
    { 'artifactId', spec.name },
    { 'version', M.VERSION },
    { 'packaging', 'pom' },
    { 'name', spec.name },
    '',
    { 'modules', mods },
    '',
    properties(spec, versions, extra),
    '',
    { 'dependencyManagement', { { 'dependencies', managed } } },
    '',
    { 'dependencies', { JUNIT_TEST } },
    '',
    {
      'build',
      { { 'pluginManagement', { { 'plugins', plugin_list(true, has_app and {} or nil) } } } },
    },
  }
end

---The pom of one module of a project with a parent.
---@param spec java-tools.new.Spec
---@param m java-tools.new.Module
---@return string
local function module_pom(spec, m)
  local nodes = {
    { 'modelVersion', '4.0.0' },
    '',
    {
      'parent',
      {
        { 'groupId', spec.group },
        { 'artifactId', spec.name },
        { 'version', M.VERSION },
        { 'relativePath', '../pom.xml' },
      },
    },
    '',
    { 'artifactId', m.name },
    { 'name', m.name },
  }

  if m.kind == 'app' then
    vim.list_extend(nodes, { '', { 'properties', { { 'exec.skip', 'false' } } } })
  end

  if #m.deps > 0 then
    local deps = {}

    for _, dep in ipairs(m.deps) do
      table.insert(deps, dependency(spec.group, dep.name))
    end

    vim.list_extend(nodes, { '', { 'dependencies', deps } })
  end

  if m.kind == 'app' then
    vim.list_extend(nodes, { '', { 'build', { { 'plugins', { plugin(EXEC[1], EXEC[2], nil, main_class(m)) } } } } })
  end

  return pom(nodes)
end

---Every Maven build file of the project, by path from the project folder.
---@param spec java-tools.new.Spec
---@param versions table<string, string>
---@return table<string, string>
function M.files(spec, versions)
  if spec.single then
    return { ['pom.xml'] = single(spec, versions) }
  end

  local out = { ['pom.xml'] = parent(spec, versions) }

  for _, m in ipairs(spec.modules) do
    out[m.dir .. '/pom.xml'] = module_pom(spec, m)
  end

  return out
end

return M
