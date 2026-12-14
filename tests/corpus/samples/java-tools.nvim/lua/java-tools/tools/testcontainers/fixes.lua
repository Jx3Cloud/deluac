---@mod java-tools.tools.testcontainers.fixes the edits of the quick fixes
---
---@brief [[
---Each fix is a function from the file's text to the new text, built from the offsets
---the scanner gave, so it can be tested without an editor. A fix changes the code in
---the file and adds the imports it needs.
---@brief ]]

local java_imports = require('java-tools.java.imports')
local scanner = require('java-tools.java.scanner')

local M = {}

M.IMPORTS = {
  Container = 'org.testcontainers.junit.jupiter.Container',
  Testcontainers = 'org.testcontainers.junit.jupiter.Testcontainers',
  ServiceConnection = 'org.springframework.boot.testcontainers.service.connection.ServiceConnection',
  DynamicPropertyRegistry = 'org.springframework.test.context.DynamicPropertyRegistry',
  DynamicPropertySource = 'org.springframework.test.context.DynamicPropertySource',
}

---@class java-tools.tc.Edit
---@field s integer
---@field e integer First byte kept after it: s == e inserts.
---@field text string

---@param text string
---@param pos integer
---@return integer
local function line_start(text, pos)
  return text:sub(1, pos - 1):match('.*\n()') or 1
end

---@param text string
---@param pos integer
---@return string
local function indent_at(text, pos)
  return text:match('^[ \t]*', line_start(text, pos))
end

-- Imports a fix can leave unused, like `@ServiceConnection` once it is swapped out.
local DROPPABLE = vim.list_extend(vim.tbl_values(M.IMPORTS), { 'org.springframework.context.annotation.Bean' })

---Applies edits from the end of the text backwards, adds the imports and drops the ones
---nothing uses anymore.
---@param text string
---@param edits java-tools.tc.Edit[]
---@param imports? string[] Simple names from `IMPORTS`.
---@return string
local function apply(text, edits, imports)
  table.sort(edits, function(a, b)
    return a.s > b.s
  end)

  for _, edit in ipairs(edits) do
    text = text:sub(1, edit.s - 1) .. edit.text .. text:sub(edit.e)
  end

  text = java_imports.add(
    text,
    vim.tbl_map(function(name)
      return M.IMPORTS[name]
    end, imports or {})
  )

  return java_imports.drop_unused(text, DROPPABLE)
end

---The edit that deletes a span, with its lines when nothing else is on them.
---@param text string
---@param s integer
---@param e integer Last byte.
---@return java-tools.tc.Edit
local function remove(text, s, e)
  local ls = line_start(text, s)
  local nl = text:find('\n', e + 1, true)
  local alone = text:sub(ls, s - 1):match('^%s*$') and text:sub(e + 1, (nl or #text + 1) - 1):match('^%s*$')

  if alone then
    return { s = ls, e = (nl or #text) + 1, text = '' }
  end

  return { s = s, e = e + 1 + #text:match('^[ \t]*', e + 1), text = '' }
end

---An annotation on its own line above the line a declaration's name is on.
---@param text string
---@param at integer Byte inside the declaration's first line.
---@param annotation string Like `@Container`.
---@return java-tools.tc.Edit
local function annotation_above(text, at, annotation)
  return { s = line_start(text, at), e = line_start(text, at), text = indent_at(text, at) .. annotation .. '\n' }
end

---Adds an annotation above a container's declaration.
---@param c java-tools.tc.Container
---@param name string `Container` or `ServiceConnection`.
---@return fun(text: string): string
function M.annotate(c, name)
  return function(text)
    return apply(text, { annotation_above(text, c.s, '@' .. name) }, { name })
  end
end

---Adds an annotation above a class.
---@param type java-tools.java.Type
---@param name string
---@return fun(text: string): string
function M.annotate_class(type, name)
  return function(text)
    return apply(text, { annotation_above(text, type.s, '@' .. name) }, { name })
  end
end

---Makes a container field static.
---@param c java-tools.tc.Container
---@return fun(text: string): string
function M.make_static(c)
  return function(text)
    local ls = line_start(text, c.s)
    local at = text:sub(ls, c.s - 1):find(scanner.simple(c.class), 1, true)

    if not at then
      return text
    end

    return apply(text, { { s = ls + at - 1, e = ls + at - 1, text = 'static ' } })
  end
end

---Pins an image without a usable tag to the one the module suggests.
---@param c java-tools.tc.Container
---@return (fun(text: string): string)|nil
function M.pin_image(c)
  local kind = c.kind
  local image = c.image

  if not kind or not image or not c.image_s then
    return nil
  end

  return function(text)
    local name = image:gsub(':latest$', '')

    return apply(text, { { s = c.image_s, e = c.image_e + 1, text = name .. ':' .. kind.tag } })
  end
end

---The `@DynamicPropertySource` method that does what `@ServiceConnection` does for a field.
---@param c java-tools.tc.Container
---@param indent string Indentation of the class's members, which is also one level inside the method.
---@return string
local function dynamic_method(c, indent)
  local lines = {
    indent .. '@DynamicPropertySource',
    indent .. ('static void %sProperties(DynamicPropertyRegistry registry) {'):format(c.name),
  }

  for _, prop in ipairs(c.kind.props) do
    local supplier = prop[2]:gsub('{c}', c.name)
    table.insert(lines, ('%s%sregistry.add("%s", %s);'):format(indent, indent, prop[1], supplier))
  end

  table.insert(lines, indent .. '}')

  return '\n\n' .. table.concat(lines, '\n')
end

---Swaps `@ServiceConnection` on a static field for a `@DynamicPropertySource` method.
---@param c java-tools.tc.Container
---@return (fun(text: string): string)|nil
function M.to_dynamic(c)
  if c.bean or not c.static or not c.kind or not c.connection then
    return nil
  end

  return function(text)
    local edits = {
      remove(text, c.connection.s, c.connection.e),
      { s = c.e + 1, e = c.e + 1, text = dynamic_method(c, indent_at(text, c.s)) },
    }

    return apply(text, edits, { 'DynamicPropertyRegistry', 'DynamicPropertySource' })
  end
end

---Whether a class is a test, where `@DynamicPropertySource` works, rather than a
---configuration class.
---@param type java-tools.java.Type
---@return boolean
local function test_class(type)
  for _, a in ipairs(type.annotations) do
    if a.name:match('Test$') or a.name == 'Testcontainers' then
      return true
    end
  end

  return false
end

---Swaps a `@ServiceConnection` container bean of a test class for a static `@Container`
---field and a `@DynamicPropertySource` method. Only a bean that returns one expression
---can move, and only in a test class: `@DynamicPropertySource` does nothing elsewhere.
---@param c java-tools.tc.Container
---@param text string
---@return (fun(text: string): string)|nil
function M.bean_to_dynamic(c, text)
  local m = c.method

  if not c.bean or not m or not m.body_s or not c.kind or not c.connection or not test_class(c.owner) then
    return nil
  end

  local expr = text:sub(m.body_s, m.body_e):match('^{%s*return%s+(.-)%s*;%s*}$')

  if not expr or expr:find(';', 1, true) then
    return nil
  end

  return function(t)
    local first = m.s

    for _, a in ipairs(m.annotations) do
      first = math.min(first, a.s)
    end

    local indent = indent_at(t, first)
    local s = line_start(t, first)
    local e = (t:find('\n', m.body_e, true) or #t) + 1
    local field = ('%s@Container\n%sstatic %s %s = %s;'):format(indent, indent, c.class, c.name, expr)
    local edits = { { s = s, e = e, text = field .. dynamic_method(c, indent) .. '\n' } }

    return apply(t, edits, { 'Container', 'DynamicPropertyRegistry', 'DynamicPropertySource' })
  end
end

---Swaps a `@DynamicPropertySource` method for `@ServiceConnection` on the container it reads.
---@param source java-tools.tc.DynamicSource
---@param c java-tools.tc.Container
---@return fun(text: string): string
function M.to_service_connection(source, c)
  return function(text)
    local m = source.method
    local first = m.annotations[1].s

    for _, a in ipairs(m.annotations) do
      first = math.min(first, a.s)
    end

    local s = line_start(text, first)
    local e = (text:find('\n', m.body_e, true) or #text) + 1

    -- Take the blank line that separated it from what is above.
    if text:sub(s - 2, s - 1) == '\n\n' then
      s = s - 1
    end

    local edits = { { s = s, e = e, text = '' }, annotation_above(text, c.s, '@ServiceConnection') }

    return apply(text, edits, { 'ServiceConnection' })
  end
end

return M
