---@mod java-tools.tools.generate.builder builder generator
---
---@brief [[
---Adds a builder to the class or record under the cursor:
---
--->java
---  Person person = Person.builder().name("Ada").age(36).build();
---<
---
---A class gets a static `builder()`, a nested `Builder` with one fluent method per
---field you pick, and a private constructor that takes the builder. A class that had
---no constructor and no final field to set keeps a no-argument one, so `new Person()`
---still compiles. A record
---builds through its canonical constructor. Generic types keep their type
---parameters. Projects with Lombok get `@Builder` instead.
---@brief ]]

local scanner = require('java-tools.java.scanner')

local M = {}

---@class java-tools.builder.Opts
---@field indent string One indent level, like four spaces.
---@field lombok boolean
---@field fields? string[] Names to build. Every buildable field by default.

---The innermost class or record that the cursor line is part of, its declaration
---line and annotations included.
---@param file java-tools.java.File
---@param text string
---@param row integer 0-based
---@param starts? integer[] Line starts of `text`, when the caller has them.
---@return java-tools.java.Type|nil
function M.type_at(file, text, row, starts)
  starts = starts or scanner.line_starts(text)
  local first = starts[row + 1] or (#text + 1)
  local last = (starts[row + 2] or (#text + 2)) - 1
  local best

  for _, t in ipairs(file.all_types) do
    if (t.kind == 'class' or t.kind == 'record') and t.s <= last and first <= t.e then
      if not best or t.s >= best.s then
        best = t
      end
    end
  end

  return best
end

---Type parameters as declared and as used: `<T extends Number, U>` and `<T, U>`.
---@param text string
---@param t java-tools.java.Type
---@return string declared, string used
local function type_params(text, t)
  local name_end = scanner.offset(scanner.line_starts(text), t.row, t.col) + #t.name
  local open = text:match('^%s*()<', name_end)

  if not open then
    return '', ''
  end

  local depth, close = 0, nil

  for i = open, #text do
    local c = text:sub(i, i)
    depth = depth + (c == '<' and 1 or c == '>' and -1 or 0)

    if depth == 0 then
      close = i
      break
    end
  end

  local declared = text:sub(open, close)
  local names = {}

  -- Names are the identifiers at depth one that start each parameter.
  local inner, level, start = declared:sub(2, -2), 0, 1

  for i = 1, #inner + 1 do
    local c = inner:sub(i, i)

    if c == '<' then
      level = level + 1
    elseif c == '>' then
      level = level - 1
    elseif (c == ',' and level == 0) or c == '' then
      table.insert(names, inner:sub(start, i - 1):match('^%s*([%w_]+)'))
      start = i + 1
    end
  end

  return declared, '<' .. table.concat(names, ', ') .. '>'
end

---Fields a builder can set: instance fields, minus final ones that already have a value.
---@param t java-tools.java.Type
---@param lines string[]
---@return java-tools.java.Field[]
function M.buildable(t, lines)
  if t.kind == 'record' then
    return t.components
  end

  return vim.tbl_filter(function(f)
    if f.modifiers.static then
      return false
    end

    local after = (lines[f.row + 1] or ''):sub(f.col + #f.name + 1)
    return not (f.modifiers.final and after:match('^%s*='))
  end, t.fields)
end

---@param t java-tools.java.Type
---@param text string
---@param lines string[]
---@return lsp.TextEdit[]
local function lombok_edits(t, text, lines)
  local starts = scanner.line_starts(text)
  local row = scanner.rc(starts, t.s)
  local indent = lines[row + 1]:match('^%s*')
  local at = { line = row, character = 0 }
  local edits = { { range = { start = at, ['end'] = at }, newText = indent .. '@Builder\n' } }

  return vim.list_extend(edits, require('java-tools.java.imports').edits(lines, { 'lombok.Builder' }))
end

---The builder code for a class or record, indented one level inside it.
---@param t java-tools.java.Type
---@param fields java-tools.java.Field[]
---@param text string
---@param base string indent of the type's members
---@param unit string one indent level
---@return string
local function builder_code(t, fields, text, base, unit)
  local declared, used = type_params(text, t)
  local self = t.name .. used
  local builder = 'Builder' .. used
  local generic = declared ~= '' and (declared .. ' ') or ''
  local diamond = declared ~= '' and '<>' or ''
  local i1, i2 = base .. unit, base .. unit .. unit
  local out = {}

  local function add(indent, line)
    table.insert(out, line == '' and '' or (indent .. line))
  end

  add('', '')
  add(base, ('public static %s%s builder() {'):format(generic, builder))
  add(i1, ('return new Builder%s();'):format(diamond))
  add(base, '}')

  if t.kind == 'class' then
    local has_ctor = vim.iter(t.methods):any(function(m)
      return m.constructor
    end)

    local needs_value = vim.iter(fields):any(function(f)
      return f.modifiers.final
    end)

    if not has_ctor and not needs_value then
      add('', '')
      add(base, ('public %s() {'):format(t.name))
      add(base, '}')
    end

    add('', '')
    add(base, ('private %s(%s builder) {'):format(t.name, builder))

    for _, f in ipairs(fields) do
      add(i1, ('this.%s = builder.%s;'):format(f.name, f.name))
    end

    add(base, '}')
  end

  add('', '')
  add(base, ('public static final class %s {'):format('Builder' .. declared))

  for _, f in ipairs(fields) do
    add(i1, ('private %s %s;'):format(f.type, f.name))
  end

  if #fields > 0 then
    add('', '')
  end

  add(i1, 'private Builder() {')
  add(i1, '}')

  for _, f in ipairs(fields) do
    add('', '')
    add(i1, ('public %s %s(%s %s) {'):format(builder, f.name, f.type, f.name))
    add(i2, ('this.%s = %s;'):format(f.name, f.name))
    add(i2, 'return this;')
    add(i1, '}')
  end

  add('', '')
  add(i1, ('public %s build() {'):format(self))

  if t.kind == 'record' then
    local names = vim.tbl_map(function(f)
      return f.name
    end, fields)
    add(i2, ('return new %s%s(%s);'):format(t.name, diamond, table.concat(names, ', ')))
  else
    add(i2, ('return new %s%s(this);'):format(t.name, diamond))
  end

  add(i1, '}')
  add(base, '}')

  return table.concat(out, '\n') .. '\n'
end

---Why the type found at the cursor can't get a builder.
---@param t java-tools.java.Type|nil
---@return string|nil
function M.blocked(t)
  if not t then
    return 'Put the cursor in a class or record'
  end

  for _, nested in ipairs(t.types) do
    if nested.name == 'Builder' then
      return t.name .. ' already has a Builder'
    end
  end

  if scanner.find(t.annotations, 'Builder') then
    return t.name .. ' already has @Builder'
  end
end

---Edits that add a builder to the type around `row`, or why there can't be one.
---@param text string
---@param lines string[]
---@param row integer 0-based cursor row
---@param opts java-tools.builder.Opts
---@return lsp.TextEdit[]|nil edits, string|nil reason
function M.edits(text, lines, row, opts)
  local starts = scanner.line_starts(text)
  local t = M.type_at(scanner.scan(text), text, row, starts)
  local reason = M.blocked(t)

  if reason then
    return nil, reason
  end

  if opts.lombok then
    return lombok_edits(t, text, lines)
  end

  local fields = M.buildable(t, lines)

  if opts.fields then
    local wanted = {}

    for _, name in ipairs(opts.fields) do
      wanted[name] = true
    end

    fields = vim.tbl_filter(function(f)
      return wanted[f.name]
    end, fields)
  end

  local close_row = scanner.rc(starts, t.e)
  local type_indent = lines[scanner.rc(starts, t.s) + 1]:match('^%s*')
  local code = builder_code(t, fields, text, type_indent .. opts.indent, opts.indent)
  local at = { line = close_row, character = 0 }

  -- A closing brace that shares its line with code, like `class A {}`, gets its own line.
  local before = lines[close_row + 1]:sub(1, select(2, scanner.rc(starts, t.e)))

  if not before:match('^%s*$') then
    at = { line = close_row, character = #before }
    code = '\n' .. code .. type_indent
  end

  return { { range = { start = at, ['end'] = at }, newText = code } }
end

---Adds a builder to the class or record under the cursor, asking which fields.
function M.run()
  local util = require('java-tools.core.util')
  local buf = vim.api.nvim_get_current_buf()
  local lines = vim.api.nvim_buf_get_lines(buf, 0, -1, false)
  local text = table.concat(lines, '\n')
  local row = vim.api.nvim_win_get_cursor(0)[1] - 1
  local opts = {
    indent = vim.bo[buf].expandtab and string.rep(' ', vim.fn.shiftwidth()) or '\t',
    lombok = require('java-tools.core.project').uses('lombok', buf),
  }

  local function apply()
    local edits, reason = M.edits(text, lines, row, opts)

    if not edits then
      util.warn(reason)
      return
    end

    vim.lsp.util.apply_text_edits(edits, buf, 'utf-16')
  end

  local t = M.type_at(scanner.scan(text), text, row)

  if opts.lombok or not t or t.kind == 'record' then
    return apply()
  end

  local fields = M.buildable(t, lines)

  if #fields == 0 then
    return apply()
  end

  require('java-tools.core.ui').checklist(fields, 'Builder fields', function(f)
    return f.type .. ' ' .. f.name
  end, function()
    return true
  end, function(picked)
    if not picked then
      return
    end

    opts.fields = vim.tbl_map(function(f)
      return f.name
    end, picked)
    apply()
  end)
end

return M
