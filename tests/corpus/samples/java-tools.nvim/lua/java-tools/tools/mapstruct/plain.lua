---@mod java-tools.tools.mapstruct.plain a hand-written mapper
---
---@brief [[
---Writes the mapper a project without MapStruct would have: a final class with a private
---constructor and static methods, or, when a nested type needs a mapper that is a bean
---of the project, a `@Component` that gets it through its constructor.
---
---Every method returns null for null, so nested calls need no guard of their own. A
---target is built the way it asks for it: a record or constructor with arguments, a
---builder, or a no-argument constructor and setters. Lists go through `stream().map`.
---Properties nothing fills are named in one short comment above the creation.
---@brief ]]

local emit = require('java-tools.tools.mapstruct.emit')
local plan = require('java-tools.tools.mapstruct.plan')
local scanner = require('java-tools.java.scanner')
local util = require('java-tools.core.util')

local M = {}

local ZERO = { boolean = 'false', char = "'\\0'" }

for _, name in ipairs { 'byte', 'short', 'int', 'long', 'float', 'double' } do
  ZERO[name] = '0'
end

---@class java-tools.mapstruct.Style
---@field static boolean Methods are static, so no collaborator is needed.
---@field indent string
---@field java integer

---The call that converts a nested value, guarded against null.
---@param c java-tools.mapstruct.Converter
---@param read string
---@return string
local function convert(c, read)
  local receiver = c.static and c.owner.name or util.lower_first(c.owner.name)

  return ('%s == null ? null : %s.%s(%s)'):format(read, receiver, c.name, read)
end

---The expression that gives a target property its value.
---@param a java-tools.mapstruct.Assignment
---@param var string
---@return string
local function value(a, var)
  local read = emit.read(var, a.source)

  return a.converter and convert(a.converter, read) or read
end

---Whether a type is built by a builder.
---@param e java-tools.java.TypeEntry
---@return boolean
local function has_builder(e)
  if scanner.find(e.type.annotations, 'Builder') then
    return true
  end

  return vim.iter(e.type.methods):any(function(m)
    return m.name == 'builder' and m.modifiers.static == true
  end)
end

---A line of a method: set by a setter, or written to a public field.
---@param t java-tools.java.Property
---@param result string
---@param expr string
---@return string
local function setter(t, result, expr)
  if t.via == 'field' then
    return ('%s.%s = %s;'):format(result, t.name, expr)
  end

  return ('%s.%s(%s);'):format(result, t.call, expr)
end

---@param d java-tools.mapstruct.Direction
---@return table<string, java-tools.mapstruct.Assignment>
local function by_target(d)
  local out = {}

  for _, a in ipairs(d.assigned) do
    out[a.target.name] = a
  end

  return out
end

---The comment that names what nothing fills, or nothing.
---@param d java-tools.mapstruct.Direction
---@return string[]
local function note(d)
  if #d.left == 0 then
    return {}
  end

  local left = vim.tbl_map(function(p)
    return p.name
  end, d.left)

  return { '// Not mapped: ' .. table.concat(left, ', ') .. '.' }
end

---Lines that create the target from `var` and return it.
---@param d java-tools.mapstruct.Direction
---@param var string
---@param result string Name for the target while it is being set up.
---@param indent string
---@return string[]
local function creation(d, var, result, indent)
  local target = d.to.type.name
  local assigned = by_target(d)
  local out = note(d)

  if has_builder(d.to) and d.to.type.kind ~= 'record' then
    out[#out + 1] = ('return %s.builder()'):format(target)

    for _, t in ipairs(d.targets) do
      local a = assigned[t.name]

      if a then
        out[#out + 1] = ('%s.%s(%s)'):format(indent:rep(2), t.name, value(a, var))
      end
    end

    out[#out + 1] = indent:rep(2) .. '.build();'

    return out
  end

  local ctor = vim.tbl_filter(function(t)
    return t.via == 'ctor'
  end, d.targets)

  table.sort(ctor, function(a, b)
    return a.index < b.index
  end)

  local args = vim.tbl_map(function(t)
    return assigned[t.name] and value(assigned[t.name], var) or ZERO[t.type] or 'null'
  end, ctor)

  local made = ('new %s(%s)'):format(target, table.concat(args, ', '))
  local sets = vim.tbl_filter(function(t)
    return assigned[t.name] and (t.via == 'setter' or t.via == 'field')
  end, d.targets)

  if #sets == 0 then
    out[#out + 1] = ('return %s;'):format(made)

    return out
  end

  out[#out + 1] = ('%s %s = %s;'):format(target, result, made)

  for _, t in ipairs(sets) do
    out[#out + 1] = setter(t, result, value(assigned[t.name], var))
  end

  vim.list_extend(out, { '', ('return %s;'):format(result) })

  return out
end

---A public method around body lines.
---@param style java-tools.mapstruct.Style
---@param signature string
---@param body string[]
---@return string
local function declare(style, signature, body)
  local i = style.indent
  local lines = { ('%s%s%s {'):format(i, style.static and 'public static ' or 'public ', signature) }

  for _, line in ipairs(body) do
    lines[#lines + 1] = line == '' and '' or i:rep(2) .. line
  end

  lines[#lines + 1] = i .. '}'

  return table.concat(lines, '\n')
end

---A method that creates the target of a direction.
---@param d java-tools.mapstruct.Direction
---@param style java-tools.mapstruct.Style
---@param name string
---@param var string
---@param result string
---@return string
local function create(d, style, name, var, result)
  local body = { ('if (%s == null) {'):format(var), style.indent .. 'return null;', '}', '' }
  vim.list_extend(body, creation(d, var, result, style.indent))

  return declare(style, ('%s %s(%s %s)'):format(d.to.type.name, name, d.from.type.name, var), body)
end

---A method that maps a list through another method.
---@param style java-tools.mapstruct.Style
---@param from string
---@param to string
---@param name string
---@param reference string The method reference that maps one element.
---@param var string
---@return string
local function list(style, from, to, name, reference, var)
  local empty = style.java >= 9 and 'List.of()' or 'Collections.emptyList()'
  local finish = style.java >= 16 and '.toList()' or '.collect(Collectors.toList())'

  local body = {
    ('if (%s == null) {'):format(var),
    style.indent .. ('return %s;'):format(empty),
    '}',
    '',
    ('return %s.stream().map(%s)%s;'):format(var, reference, finish),
  }

  return declare(style, ('List<%s> %s(List<%s> %s)'):format(to, name, from, var), body)
end

---A method that copies a source onto an existing target through its setters, or nil
---when the target has none.
---@param d java-tools.mapstruct.Direction
---@param style java-tools.mapstruct.Style
---@param name string
---@param var string
---@param result string
---@return string|nil
local function update(d, style, name, var, result)
  local assigned = by_target(d)

  local sets = vim.tbl_filter(function(t)
    return assigned[t.name] and (t.via == 'setter' or t.via == 'field')
  end, d.targets)

  if #sets == 0 then
    return nil
  end

  local body = { ('if (%s == null || %s == null) {'):format(var, result), style.indent .. 'return;', '}', '' }

  for _, t in ipairs(sets) do
    body[#body + 1] = setter(t, result, value(assigned[t.name], var))
  end

  return declare(style, ('void %s(%s %s, %s %s)'):format(name, d.from.type.name, var, d.to.type.name, result), body)
end

---The mappers of the project that the plans call without a static method.
---@param plans java-tools.mapstruct.Direction[]
---@return java-tools.java.Type[]
local function collaborators(plans)
  local out, seen = {}, {}

  for _, d in ipairs(plans) do
    for _, a in ipairs(d.assigned) do
      local c = a.converter

      if c and not c.static and not seen[c.owner] then
        seen[c.owner] = true
        out[#out + 1] = c.owner
      end
    end
  end

  return out
end

---The head of the class: annotation, constructor, and the collaborators it holds.
---@param o java-tools.mapstruct.Opts
---@param style java-tools.mapstruct.Style
---@param owners java-tools.java.Type[]
---@return string
local function opening(o, style, owners)
  local i = style.indent
  local lines = { ('public final class %s {'):format(o.name), '' }

  if style.static then
    vim.list_extend(lines, { ('%sprivate %s() {'):format(i, o.name), i .. '}' })

    return table.concat(lines, '\n')
  end

  local params = {}

  for _, owner in ipairs(owners) do
    local field = util.lower_first(owner.name)
    params[#params + 1] = owner.name .. ' ' .. field
    lines[#lines + 1] = ('%sprivate final %s %s;'):format(i, owner.name, field)
  end

  vim.list_extend(lines, { '', ('%spublic %s(%s) {'):format(i, o.name, table.concat(params, ', ')) })

  for _, owner in ipairs(owners) do
    local field = util.lower_first(owner.name)
    lines[#lines + 1] = ('%sthis.%s = %s;'):format(i:rep(2), field, field)
  end

  lines[#lines + 1] = i .. '}'

  return table.concat(lines, '\n')
end

---The source of a hand-written mapper file, or nil when nothing is left to write.
---@param o java-tools.mapstruct.Opts
---@return string|nil
function M.render(o)
  local n = plan.names(o.source.type, o.target.type)
  local forward = plan.direction(o.model, o.source, o.target, 'plain')
  local back = (o.back or o.update) and plan.direction(o.model, o.target, o.source, 'plain')
  local plans = {}

  if not o.factory then
    plans[#plans + 1] = forward
  end

  if o.back and back then
    plans[#plans + 1] = back
  end

  local owners = collaborators(plans)
  local style = { static = #owners == 0, indent = o.indent, java = o.java }
  local this = style.static and o.name .. '::' or 'this::'
  local methods = {}

  if not o.factory then
    methods[#methods + 1] = create(forward, style, n.forward, n.source_var, n.target_var)
  end

  if o.lists then
    local reference = o.factory and (o.target.type.name .. '::from') or (this .. n.forward)
    local name = plan.plural(n.forward)
    local var = plan.plural(n.source_var)
    methods[#methods + 1] = list(style, o.source.type.name, o.target.type.name, name, reference, var)
  end

  if back and #back.targets > 0 and o.back then
    methods[#methods + 1] = create(back, style, n.back, n.target_var, n.source_var)

    if o.lists then
      local reference = this .. n.back
      local var = plan.plural(n.target_var)
      methods[#methods + 1] = list(style, o.target.type.name, o.source.type.name, plan.plural(n.back), reference, var)
    end
  end

  local updating = back and o.update and update(back, style, n.update, n.target_var, n.source_var)

  if updating then
    methods[#methods + 1] = updating
  end

  if #methods == 0 then
    return nil
  end

  local imports = { o.source.type.qualified, o.target.type.qualified }

  if o.lists then
    table.insert(imports, 'java.util.List')

    if style.java < 16 then
      table.insert(imports, 'java.util.stream.Collectors')
    end

    if style.java < 9 then
      table.insert(imports, 'java.util.Collections')
    end
  end

  for _, owner in ipairs(owners) do
    table.insert(imports, owner.qualified)
  end

  local annotation = ''

  if o.spring and not style.static then
    table.insert(imports, 'org.springframework.stereotype.Component')
    annotation = '@Component\n'
  end

  return ('%s%s%s\n\n%s\n}\n'):format(
    emit.head(o.package, imports, o.root),
    annotation,
    opening(o, style, owners),
    table.concat(methods, '\n\n')
  )
end

return M
