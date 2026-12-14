---@mod java-tools.tools.designer.source entity source edits
---
---@brief [[
---Pure text transforms on a Java source file: add a field with its annotations,
---imports and accessors, remove one, and rewrite an annotation. Each takes the file's
---text and returns the new text, so they are easy to test and to apply as small diffs.
---
---Accessors are only written when the class has no Lombok @Data, @Getter or @Setter.
---@brief ]]

local imports_lib = require('java-tools.java.imports')
local layout = require('java-tools.tools.designer.source.layout')
local scanner = require('java-tools.java.scanner')

local M = {}

---@class java-tools.designer.FieldSpec
---@field name string
---@field type string Java type as written, like `String` or `List<Order>`.
---@field annotations string[] Annotation lines without indentation, like `@Column(nullable = false)`.
---@field imports string[] Fully qualified names to import.
---@field init? string Initializer, like `new ArrayList<>()`.
---@field accessors? boolean Write a getter and setter when the class has no Lombok.

---@param text string
---@param name string Simple class name.
---@return java-tools.java.Type|nil, java-tools.java.File
function M.find_type(text, name)
  local file = scanner.scan(text)

  for _, t in ipairs(file.all_types) do
    if t.name == name then
      return t, file
    end
  end

  return nil, file
end

---Whether the class gets accessors from Lombok.
---@param t java-tools.java.Type
---@return boolean getters, boolean setters
function M.lombok(t)
  local data = scanner.find(t.annotations, 'Data') ~= nil
  local value = scanner.find(t.annotations, 'Value') ~= nil

  return data or value or scanner.find(t.annotations, 'Getter') ~= nil,
    data or scanner.find(t.annotations, 'Setter') ~= nil
end

---The JPA package a file uses: jakarta.persistence or javax.persistence.
---@param file java-tools.java.File
---@return string
function M.jpa_package(file)
  for _, imp in ipairs(file.imports) do
    if imp:find('^javax%.persistence') then
      return 'javax.persistence'
    end
  end

  return 'jakarta.persistence'
end

---Adds a field to a class: after its last field, with annotations, imports and,
---without Lombok, a getter and setter before the closing brace.
---@param text string
---@param class string
---@param spec java-tools.designer.FieldSpec
---@return string|nil text, string|nil err
function M.add_field(text, class, spec)
  local t = M.find_type(text, class)

  if not t then
    return nil, 'class ' .. class .. ' not found'
  end

  for _, f in ipairs(t.fields) do
    if f.name == spec.name then
      return nil, class .. ' already has a field ' .. spec.name
    end
  end

  local lines = vim.split(text, '\n', { plain = true })
  local starts = scanner.line_starts(text)
  local indent = layout.body_indent(lines, t)
  local close_row = (scanner.rc(starts, t.e)) + 1

  -- After the last field, or right after the class's opening brace.
  local after

  if #t.fields > 0 then
    after = layout.field_end_row(text, starts, t.fields[#t.fields])
  else
    local open = text:find('{', t.s, true)
    after = open and (scanner.rc(starts, open)) + 1 or close_row - 1
  end

  local block = { '' }

  for _, a in ipairs(spec.annotations) do
    block[#block + 1] = indent .. a
  end

  block[#block + 1] = ('%sprivate %s %s%s;'):format(
    indent,
    spec.type,
    spec.name,
    spec.init and (' = ' .. spec.init) or ''
  )

  local getters, setters = M.lombok(t)
  local acc = spec.accessors ~= false and layout.accessors(indent, spec, not getters, not setters) or {}

  -- Bottom first, so earlier rows stay valid.
  if #acc > 0 then
    for k, l in ipairs(acc) do
      table.insert(lines, close_row - 1 + k, l)
    end
  end

  for k, l in ipairs(block) do
    table.insert(lines, after + k, l)
  end

  return imports_lib.add(table.concat(lines, '\n'), spec.imports or {})
end

---Drops the imports that only the removed code used. Imports the file already had no use
---for stay: they are the author's business.
---@param before string Text before the removal.
---@param after string Text after it.
---@param removed string The code that went.
---@return string
local function prune_imports(before, after, removed)
  local file = scanner.scan(before)
  local names = {}

  for _, imp in ipairs(vim.list_extend(vim.list_slice(file.imports), file.static_imports or {})) do
    local simple = imp:match('([%w_]+)$')

    if simple and removed:find('%f[%w_]' .. simple .. '%f[^%w_]') then
      names[#names + 1] = imp
    end
  end

  return imports_lib.drop_unused(after, names)
end

---Removes a field with its annotations, and its getter and setter when present.
---@param text string
---@param class string
---@param name string
---@return string|nil text, string|nil err
function M.remove_field(text, class, name)
  local t = M.find_type(text, class)

  if not t then
    return nil, 'class ' .. class .. ' not found'
  end

  local field

  for _, f in ipairs(t.fields) do
    if f.name == name then
      field = f
    end
  end

  if not field then
    return nil, class .. ' has no field ' .. name
  end

  local lines = vim.split(text, '\n', { plain = true })
  local starts = scanner.line_starts(text)
  local ranges = {}
  local first = layout.decl_start_row(lines, field)
  local last = layout.field_end_row(text, starts, field)

  -- Take one blank line with it so the spacing stays even.
  if lines[first - 1] == '' then
    first = first - 1
  end

  ranges[#ranges + 1] = { first, last }

  local cap = name:sub(1, 1):upper() .. name:sub(2)
  local wanted = { ['get' .. cap] = true, ['is' .. cap] = true, ['set' .. cap] = true }

  for _, m in ipairs(t.methods) do
    if wanted[m.name] and m.body_e and #m.params <= 1 then
      local s = layout.decl_start_row(lines, m)
      local e = (scanner.rc(starts, m.body_e)) + 1

      if lines[s - 1] == '' then
        s = s - 1
      end

      ranges[#ranges + 1] = { s, e }
    end
  end

  table.sort(ranges, function(a, b)
    return a[1] > b[1]
  end)

  local removed = {}

  for _, r in ipairs(ranges) do
    for _ = r[1], r[2] do
      removed[#removed + 1] = table.remove(lines, r[1])
    end
  end

  return prune_imports(text, table.concat(lines, '\n'), table.concat(removed, '\n'))
end

---Replaces or adds an annotation on a field. `text_or_nil` nil removes it.
---@param text string
---@param class string
---@param field_name string
---@param ann string Simple annotation name, like `Column`.
---@param new string|nil New annotation, like `@Column(nullable = false)`.
---@param imports? string[]
---@return string|nil text, string|nil err
function M.set_annotation(text, class, field_name, ann, new, imports)
  local t = M.find_type(text, class)

  if not t then
    return nil, 'class ' .. class .. ' not found'
  end

  local field

  for _, f in ipairs(t.fields) do
    if f.name == field_name then
      field = f
    end
  end

  if not field then
    return nil, class .. ' has no field ' .. field_name
  end

  local a = scanner.find(field.annotations, ann)

  if a then
    local before, after = text:sub(1, a.s - 1), text:sub(a.e + 1)
    local ann_text = text:sub(a.s, a.e)

    if new then
      text = before .. new .. after
    else
      -- Drop the annotation and its line when it stood alone.
      local line_start = before:match('.*()\n') or 0
      local rest = after:match('^[ \t]*\n')

      if before:sub(line_start + 1):match('^%s*$') and rest then
        text = before:sub(1, line_start) .. after:sub(#rest + 1)
      else
        text = before .. after:gsub('^ ', '', 1)
      end

      text = prune_imports(before .. ann_text .. after, text, ann_text)
    end
  elseif new then
    local lines = vim.split(text, '\n', { plain = true })
    local indent = (lines[field.row + 1] or ''):match('^(%s*)')

    -- Right above the declaration line, after the annotations already there.
    table.insert(lines, field.row + 1, indent .. new)
    text = table.concat(lines, '\n')
  else
    return text
  end

  return imports_lib.add(text, imports or {})
end

---Builds `@Name(k = v, ...)` from ordered pairs, dropping nil values. No pairs gives `@Name`.
---@param name string
---@param args { [1]: string, [2]: string|nil }[]
---@return string
function M.annotation(name, args)
  local parts = {}

  for _, kv in ipairs(args) do
    if kv[2] ~= nil then
      parts[#parts + 1] = kv[1] == 'value' and kv[2] or (kv[1] .. ' = ' .. kv[2])
    end
  end

  if #parts == 0 then
    return '@' .. name
  end

  return ('@%s(%s)'):format(name, table.concat(parts, ', '))
end

return M
