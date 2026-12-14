---@mod java-tools.tools.maven.pom.read what a pom.xml says
---
---@brief [[
---Reads the project, parent, properties, dependencies, plugins, profiles and modules of a
---pom.xml, and resolves `${property}` values with the pom's own properties.
---@brief ]]

local xml = require('java-tools.tools.maven.pom.parse')

local M = {}

---@class java-tools.pom.Dep
---@field g string
---@field a string
---@field v string|nil Version as written, maybe `${prop}`.
---@field scope string|nil
---@field type string|nil
---@field classifier string|nil
---@field node java-tools.pom.Node
---@field managed boolean In <dependencyManagement>.
---@field plugin boolean A <plugin>, not a dependency.

---@class java-tools.pom.Info
---@field root java-tools.pom.Node
---@field project java-tools.pom.Node|nil
---@field parent { g: string, a: string, v: string, node: java-tools.pom.Node }|nil
---@field g string|nil
---@field a string|nil
---@field v string|nil
---@field packaging string
---@field properties table<string, { value: string, node: java-tools.pom.Node }>
---@field deps java-tools.pom.Dep[] Every dependency, managed ones too.
---@field plugins java-tools.pom.Dep[]
---@field profiles { id: string, active_by_default: boolean }[]
---@field modules string[]

---Reads what the tools need from a pom.xml.
---@param text string
---@return java-tools.pom.Info
function M.read(text)
  local root = xml.parse(text)
  local project = xml.child(root, 'project')
  local info = {
    root = root,
    project = project,
    packaging = 'jar',
    properties = {},
    deps = {},
    plugins = {},
    profiles = {},
    modules = {},
  }

  if not project then
    return info
  end

  info.g = xml.child_text(project, 'groupId')
  info.a = xml.child_text(project, 'artifactId')
  info.v = xml.child_text(project, 'version')
  info.packaging = xml.child_text(project, 'packaging') or 'jar'

  local parent = xml.child(project, 'parent')

  if parent then
    info.parent = {
      g = xml.child_text(parent, 'groupId'),
      a = xml.child_text(parent, 'artifactId'),
      v = xml.child_text(parent, 'version'),
      node = parent,
    }
    info.g = info.g or info.parent.g
    info.v = info.v or info.parent.v
  end

  local props = xml.child(project, 'properties')

  for _, p in ipairs(props and props.children or {}) do
    info.properties[p.name] = { value = p.text or '', node = p }
  end

  local function deps_of(list, managed)
    for _, d in ipairs(list and list.children or {}) do
      if d.name == 'dependency' then
        table.insert(info.deps, {
          g = xml.child_text(d, 'groupId') or '',
          a = xml.child_text(d, 'artifactId') or '',
          v = xml.child_text(d, 'version'),
          scope = xml.child_text(d, 'scope'),
          type = xml.child_text(d, 'type'),
          classifier = xml.child_text(d, 'classifier'),
          node = d,
          managed = managed,
          plugin = false,
        })
      end
    end
  end

  deps_of(xml.child(project, 'dependencies'), false)
  deps_of(xml.find(project, 'dependencyManagement/dependencies'), true)

  local function plugins_of(list, managed)
    for _, p in ipairs(list and list.children or {}) do
      if p.name == 'plugin' then
        table.insert(info.plugins, {
          g = xml.child_text(p, 'groupId') or 'org.apache.maven.plugins',
          a = xml.child_text(p, 'artifactId') or '',
          v = xml.child_text(p, 'version'),
          node = p,
          managed = managed,
          plugin = true,
        })
      end
    end
  end

  plugins_of(xml.find(project, 'build/plugins'), false)
  plugins_of(xml.find(project, 'build/pluginManagement/plugins'), true)

  for _, p in ipairs((xml.child(project, 'profiles') or { children = {} }).children) do
    if p.name == 'profile' then
      local id = xml.child_text(p, 'id')

      if id then
        local act = xml.find(p, 'activation/activeByDefault')
        table.insert(info.profiles, { id = id, active_by_default = act ~= nil and act.text == 'true' })
      end
    end
  end

  for _, m in ipairs((xml.child(project, 'modules') or { children = {} }).children) do
    if m.name == 'module' and m.text then
      table.insert(info.modules, m.text)
    end
  end

  return info
end

---Resolves `${prop}` in a value with the pom's own properties.
---@param info java-tools.pom.Info
---@param value string|nil
---@return string|nil
function M.resolve(info, value)
  if not value then
    return nil
  end

  for _ = 1, 5 do
    local changed = false

    value = value:gsub('%${([^}]+)}', function(name)
      if name == 'project.version' then
        changed = true
        return info.v
      end

      local p = info.properties[name]

      if p then
        changed = true
        return p.value
      end
    end)

    if not changed then
      break
    end
  end

  return value
end

return M
