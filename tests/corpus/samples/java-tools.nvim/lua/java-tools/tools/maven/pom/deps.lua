---@mod java-tools.tools.maven.pom.deps dependency edits of a pom.xml
---
---@brief [[
---Adds, manages, removes and re-versions dependencies by editing the lines of a pom.xml
---the way a person would, with the file's own indentation.
---@brief ]]

local edit = require('java-tools.tools.maven.pom.edit')
local read = require('java-tools.tools.maven.pom.read')
local xml = require('java-tools.tools.maven.pom.parse')

local M = {}

---Lines of a `<dependency>` block.
---@param dep { g: string, a: string, v?: string, scope?: string, optional?: boolean, type?: string }
---@param indent string indentation of `<dependency>`
---@param unit string
---@return string[]
function M.dependency_lines(dep, indent, unit)
  local inner = indent .. unit
  local lines = {
    indent .. '<dependency>',
    inner .. '<groupId>' .. dep.g .. '</groupId>',
    inner .. '<artifactId>' .. dep.a .. '</artifactId>',
  }

  if dep.v then
    table.insert(lines, inner .. '<version>' .. dep.v .. '</version>')
  end

  if dep.type and dep.type ~= 'jar' then
    table.insert(lines, inner .. '<type>' .. dep.type .. '</type>')
  end

  if dep.scope and dep.scope ~= 'compile' then
    table.insert(lines, inner .. '<scope>' .. dep.scope .. '</scope>')
  end

  if dep.optional then
    table.insert(lines, inner .. '<optional>true</optional>')
  end

  table.insert(lines, indent .. '</dependency>')

  return lines
end

---Finds an existing direct dependency.
---@param info java-tools.pom.Info
---@param g string
---@param a string
---@return java-tools.pom.Dep|nil
function M.find_dep(info, g, a)
  for _, d in ipairs(info.deps) do
    if not d.managed and d.g == g and d.a == a then
      return d
    end
  end
end

---Edit that appends a dependency inside an existing <dependencies> element.
---@param text string
---@param deps table the <dependencies> node
---@param dep table
---@param unit string one level of indentation
---@return java-tools.pom.Edit
local function append_to(text, deps, dep, unit)
  local existing

  for _, c in ipairs(deps.children) do
    if c.name == 'dependency' then
      existing = c
    end
  end

  local dep_indent = existing and edit.indent_at(text, existing.open_s) or (edit.indent_at(text, deps.open_s) .. unit)
  local row = edit.pos(text, deps.close_s)
  local close_line = vim.split(text, '\n', { plain = true })[row + 1]

  -- `<dependencies></dependencies>` on one line: rewrite that line.
  if not close_line:match('^%s*</dependencies>') and edit.pos(text, deps.open_s) == row then
    local base = close_line:match('^%s*')
    local out = { base .. '<dependencies>' }
    vim.list_extend(out, M.dependency_lines(dep, base .. unit, unit))
    table.insert(out, base .. '</dependencies>')
    return { row = row, del = 1, lines = out }
  end

  return { row = row, del = 0, lines = M.dependency_lines(dep, dep_indent, unit) }
end

---Edit that adds a new block, like <dependencies>, before the first of `anchors` or
---at the end of the project.
---@param text string
---@param info java-tools.pom.Info
---@param anchors string[] child elements of <project> to insert before
---@param block fun(base: string, unit: string): string[]
---@return java-tools.pom.Edit
local function new_block(text, info, anchors, block)
  local unit = edit.indent_unit(text)
  local anchor

  for _, name in ipairs(anchors) do
    anchor = anchor or xml.child(info.project, name)
  end

  local row, base

  if anchor then
    row = edit.pos(text, anchor.open_s)
    base = edit.indent_at(text, anchor.open_s)
  else
    row = edit.pos(text, info.project.close_s or #text)
    base = unit
  end

  local out = block(base, unit)

  if anchor then
    table.insert(out, '')
  end

  return { row = row, del = 0, lines = out }
end

---Edit that adds a dependency to the project's <dependencies>, creating the block when
---there is none. Returns nil when it is already there.
---@param text string
---@param dep { g: string, a: string, v?: string, scope?: string, optional?: boolean, type?: string }
---@return java-tools.pom.Edit|nil edit, string|nil why
function M.add_dependency(text, dep)
  local info = read.read(text)

  if not info.project then
    return nil, 'no <project> element'
  end

  if M.find_dep(info, dep.g, dep.a) then
    return nil, dep.g .. ':' .. dep.a .. ' is already a dependency'
  end

  local deps = xml.child(info.project, 'dependencies')

  if deps and deps.close_s then
    return append_to(text, deps, dep, edit.indent_unit(text))
  end

  return new_block(text, info, { 'build', 'profiles' }, function(base, unit)
    local out = { base .. '<dependencies>' }
    vim.list_extend(out, M.dependency_lines(dep, base .. unit, unit))
    table.insert(out, base .. '</dependencies>')
    return out
  end)
end

---Edit that manages a dependency's version in <dependencyManagement>, creating the
---block when there is none. Returns nil when it is managed there already.
---@param text string
---@param dep { g: string, a: string, v: string, scope?: string, type?: string }
---@return java-tools.pom.Edit|nil edit, string|nil why
function M.add_managed(text, dep)
  local info = read.read(text)

  if not info.project then
    return nil, 'no <project> element'
  end

  for _, d in ipairs(info.deps) do
    if d.managed and d.g == dep.g and d.a == dep.a then
      return nil, dep.g .. ':' .. dep.a .. ' is managed already'
    end
  end

  local deps = xml.find(info.project, 'dependencyManagement/dependencies')

  if deps and deps.close_s then
    return append_to(text, deps, dep, edit.indent_unit(text))
  end

  return new_block(text, info, { 'dependencies', 'build', 'profiles' }, function(base, unit)
    local out = { base .. '<dependencyManagement>', base .. unit .. '<dependencies>' }
    vim.list_extend(out, M.dependency_lines(dep, base .. unit .. unit, unit))
    vim.list_extend(out, { base .. unit .. '</dependencies>', base .. '</dependencyManagement>' })
    return out
  end)
end

---Edit that removes a direct dependency, with its block.
---@param text string
---@param g string
---@param a string
---@return java-tools.pom.Edit|nil
function M.remove_dependency(text, g, a)
  local info = read.read(text)
  local d = M.find_dep(info, g, a)

  if not d or not d.node.close_e then
    return nil
  end

  local row = edit.pos(text, d.node.open_s)
  local erow = edit.pos(text, d.node.close_e)

  return { row = row, del = erow - row + 1, lines = {} }
end

---Edit that sets the version of a dependency or plugin. When the version is a
---`${property}`, the property changes instead.
---@param text string
---@param dep java-tools.pom.Dep
---@param version string
---@return java-tools.pom.Edit|nil
function M.set_version(text, dep, version)
  local info = read.read(text)
  local vnode = xml.child(dep.node, 'version')

  if not vnode then
    return nil
  end

  local prop = (vnode.text or ''):match('^%${([^}]+)}$')

  if prop then
    local p = info.properties[prop]

    if p then
      return edit.set_text(text, p.node, version)
    end

    return nil
  end

  return edit.set_text(text, vnode, version)
end

return M
