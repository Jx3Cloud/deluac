---@mod java-tools.tools.new.java.model modules of a new Java project
---
---@brief [[
---What the wizard asks becomes a list of modules, libraries and applications with the
---libraries each one uses. This file checks the names, refuses dependency cycles and gives
---every module its folder, package and class names. The Maven writer, the Gradle writer and
---the Java sources all read the same model.
---@brief ]]

local M = {}

---@class java-tools.new.Module
---@field name string folder and artifact name
---@field kind 'app'|'lib'
---@field uses string[] names of the libraries it uses
---@field pkg string Java package
---@field class string main class: the library class or `Main`
---@field dir string folder under the project, `.` for a single module
---@field deps java-tools.new.Module[] the libraries it uses, resolved

---@class java-tools.new.Spec
---@field tool 'maven'|'gradle-kotlin'|'gradle-groovy'
---@field name string project name
---@field group string
---@field package string base package
---@field java integer Java release
---@field dir string where the project goes
---@field modules java-tools.new.Module[]
---@field single boolean one module and no parent build

local KEYWORDS = {}

for w in
  ([[abstract assert boolean break byte case catch char class const continue default do double else enum extends
final finally float for goto if implements import instanceof int interface long native new package private
protected public return short static strictfp super switch synchronized this throw throws transient try void
volatile while true false null var record yield sealed permits non-sealed _]]):gmatch('%S+')
do
  KEYWORDS[w] = true
end

-- Class names that would hide a java.lang type or clash with the JUnit imports of the tests.
local TAKEN = {}

for w in
  ([[Main String Object Integer Long Short Byte Double Float Boolean Character Number Math System Class Thread
Runtime Process Record Enum Void Iterable Override Exception Error Throwable Test Assertions Deprecated]]):gmatch(
    '%S+'
  )
do
  TAKEN[w] = true
end

---Whether a dotted name is a legal Java package.
---@param pkg string
---@return boolean ok, string|nil err
function M.valid_package(pkg)
  for seg in (pkg .. '.'):gmatch('([^.]*)%.') do
    if not seg:match('^[a-z][a-z0-9_]*$') then
      return false, ('%s is not a package name: use lowercase words separated by dots, like com.example'):format(pkg)
    end

    if KEYWORDS[seg] then
      return false, ('%s is not a package name: %s is a Java keyword'):format(pkg, seg)
    end
  end

  return true
end

---Whether text is a Maven group id the wizard accepts: lowercase words separated by dots.
---@param group string
---@return boolean ok, string|nil err
function M.valid_group(group)
  for seg in (group .. '.'):gmatch('([^.]*)%.') do
    if not seg:match('^[a-z][a-z0-9_-]*$') then
      return false, ('%s is not a group id: use lowercase letters, digits and dots, like com.example'):format(group)
    end
  end

  return true
end

---Whether text is a project or module name: lowercase words joined by - or _.
---@param name string
---@return boolean ok, string|nil err
function M.valid_name(name)
  if not name:match('^[a-z][a-z0-9_-]*$') or name:find('[-_][-_]') or name:find('[-_]$') then
    return false, ('%s is not a name: use lowercase letters, digits, - and _, starting with a letter'):format(name)
  end

  return true
end

---The base package a group id suggests: its words without dashes.
---@param group string
---@return string
function M.package_of_group(group)
  return (group:gsub('-', ''))
end

---The package segment of a module name: `pricing-core` gives `pricingcore`.
---@param name string
---@return string
function M.segment(name)
  return (name:gsub('[-_]', ''))
end

---The class a module is named after: `pricing-core` gives `PricingCore`.
---@param name string
---@return string
function M.class_name(name)
  local out = {}

  for word in name:gmatch('[^-_]+') do
    table.insert(out, word:sub(1, 1):upper() .. word:sub(2))
  end

  return table.concat(out)
end

---Splits a comma or space separated list of names. `-` or `none` is the empty list.
---@param text string
---@return string[]
function M.names(text)
  local out = {}

  for name in text:gmatch('[^,%s]+') do
    if name ~= '-' and name:lower() ~= 'none' then
      table.insert(out, name)
    end
  end

  return out
end

---Finds a dependency cycle among the modules.
---@param modules java-tools.new.Module[]
---@param byname table<string, java-tools.new.Module>
---@return string[]|nil path names around the cycle, the first one repeated at the end
local function find_cycle(modules, byname)
  local state, stack = {}, {}

  local function visit(m)
    if state[m.name] == 'done' then
      return nil
    end

    if state[m.name] == 'open' then
      local path = { m.name }

      for i = #stack, 1, -1 do
        table.insert(path, 1, stack[i])

        if stack[i] == m.name then
          return path
        end
      end
    end

    state[m.name] = 'open'
    table.insert(stack, m.name)

    for _, use in ipairs(m.uses) do
      local found = byname[use] and visit(byname[use])

      if found then
        return found
      end
    end

    table.remove(stack)
    state[m.name] = 'done'
  end

  for _, m in ipairs(modules) do
    local found = visit(m)

    if found then
      return found
    end
  end
end

---Checks the names and the dependencies of a project and fills in what the writers need:
---each module's package, class, folder and resolved dependencies, and the modules ordered
---so a library comes before everything that uses it.
---@param spec java-tools.new.Spec
---@return java-tools.new.Spec|nil spec the same table, filled in
---@return string|nil err why the project cannot be made
function M.build(spec)
  local ok, err = M.valid_group(spec.group)

  if ok then
    ok, err = M.valid_package(spec.package)
  end

  if ok then
    ok, err = M.valid_name(spec.name)
  end

  if not ok then
    return nil, err
  end

  if #spec.modules == 0 then
    return nil, 'A project needs at least one library or application.'
  end

  spec.single = #spec.modules == 1

  local byname, segments, classes = {}, {}, {}

  for _, m in ipairs(spec.modules) do
    m.uses = m.uses or {}

    ok, err = M.valid_name(m.name)

    if not ok then
      return nil, err
    end

    local seg, class = M.segment(m.name), m.kind == 'app' and 'Main' or M.class_name(m.name)

    if byname[m.name] or segments[seg] then
      return nil, ('Two modules are called %s. Every module needs its own name.'):format(m.name)
    end

    if m.kind == 'lib' and (TAKEN[class] or classes[class]) then
      return nil,
        ('A library called %s would give a class named %s, which clashes. Pick another name.'):format(m.name, class)
    end

    if KEYWORDS[seg] then
      return nil, ('%s is not a module name: %s is a Java keyword'):format(m.name, seg)
    end

    byname[m.name], segments[seg], classes[class] = m, true, true
    m.class = class
    m.pkg = spec.single and spec.package or (spec.package .. '.' .. seg)
    m.dir = spec.single and '.' or m.name
  end

  for _, m in ipairs(spec.modules) do
    m.deps = {}

    for _, use in ipairs(m.uses) do
      local dep = byname[use]

      if not dep then
        return nil, ('%s uses %s, which is not one of the modules.'):format(m.name, use)
      end

      if dep.kind ~= 'lib' then
        return nil, ('%s uses %s, but an application cannot be used by another module.'):format(m.name, use)
      end

      table.insert(m.deps, dep)
    end
  end

  local cycle = find_cycle(spec.modules, byname)

  if cycle then
    return nil,
      ('The libraries depend on each other in a circle: %s. Break the circle and try again.'):format(
        table.concat(cycle, ' -> ')
      )
  end

  local ordered, placed = {}, {}

  local function place(m)
    if placed[m.name] then
      return
    end

    placed[m.name] = true

    for _, dep in ipairs(m.deps) do
      place(dep)
    end

    table.insert(ordered, m)
  end

  for _, kind in ipairs { 'lib', 'app' } do
    for _, m in ipairs(spec.modules) do
      if m.kind == kind then
        place(m)
      end
    end
  end

  spec.modules = ordered

  return spec
end

return M
