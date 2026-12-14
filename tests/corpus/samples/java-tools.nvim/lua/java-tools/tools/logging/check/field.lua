---@mod java-tools.tools.logging.check.field the logger of a class
---
---@brief [[
---Finds the logger a class has, and writes the edits that give it one: the
---`private static final Logger log = LoggerFactory.getLogger(Name.class);` field at the top of
---the class, or Lombok's `@Slf4j` above it when the project uses Lombok and the file
---already imports it. The logger belongs to the top-level class, which nested classes
---can reach, since an inner class could not hold a static field before Java 16.
---@brief ]]

local code = require('java-tools.tools.modern.code')
local scanner = require('java-tools.java.scanner')
local types = require('java-tools.java.scanner.types')

local M = {}

M.IMPORTS = { 'org.slf4j.Logger', 'org.slf4j.LoggerFactory' }
M.LOMBOK_IMPORT = 'lombok.extern.slf4j.Slf4j'

---The top-level type that holds byte offset `pos`.
---@param f java-tools.concurrency.File
---@param pos integer
---@return java-tools.java.Type|nil
function M.top_type(f, pos)
  for _, ty in ipairs(f:parsed().types) do
    if pos >= ty.s and pos <= ty.e then
      return ty
    end
  end
end

---The name of the logger a class has: a `Logger` field, or `log` from `@Slf4j`.
---@param ty java-tools.java.Type
---@return string|nil
function M.existing(ty)
  for _, field in ipairs(ty.fields) do
    if field.type == 'Logger' or field.type == 'org.slf4j.Logger' then
      return field.name
    end
  end

  if types.find(ty.annotations, 'Slf4j') then
    return 'log'
  end
end

local KEYWORDS = { class = true, interface = true, enum = true, record = true }

---Index of the `{` that opens the body of a type, and the first token of its declaration.
---@param f java-tools.concurrency.File
---@param ty java-tools.java.Type
---@return integer|nil open, integer first
local function body(f, ty)
  local first = code.tok_index(f, ty.s)
  local k = first

  while f.toks[k] and not (f.toks[k].t == 'ident' and KEYWORDS[f.toks[k].v]) do
    k = f:is(k, '(') and f:pair(k) or k
    k = k + 1
  end

  while f.toks[k] and not f:is(k, '{') do
    k = (f:is(k, '<') and f:generic_end(k)) or (f:is(k, '(') and f:pair(k)) or k
    k = k + 1
  end

  return f:is(k, '{') and k or nil, first
end

---Whether the file uses Lombok, and so can take `@Slf4j`.
---@param f java-tools.concurrency.File
---@return boolean
local function lombok(f)
  return f.project.uses.lombok == true and f.text:find('import lombok.', 1, true) ~= nil
end

---A name for a logger the type can hold: `log`, or `logger` when `log` is taken.
---@param ty java-tools.java.Type
---@return string
local function free_name(ty)
  for _, field in ipairs(ty.fields) do
    if field.name == 'log' then
      return 'logger'
    end
  end

  return 'log'
end

---The edits that give a type a logger.
---@param f java-tools.concurrency.File
---@param ty java-tools.java.Type A top-level class, enum or record.
---@return { edits: table[], imports: string[], name: string }|nil
function M.add(f, ty)
  local open, first = body(f, ty)

  if not open or (ty.kind ~= 'class' and ty.kind ~= 'record') then
    return nil
  end

  if ty.kind == 'class' and lombok(f) and free_name(ty) == 'log' then
    local at = f.starts[scanner.rc(f.starts, f.toks[first].s) + 1]

    return {
      edits = { { s = at, e = at, text = code.indent(f, f.toks[first].s) .. '@Slf4j\n' } },
      imports = { M.LOMBOK_IMPORT },
      name = 'log',
    }
  end

  local name = free_name(ty)
  local indent = code.indent(f, f.toks[open].s) .. code.unit(code.indent(f, f.toks[open].s))
  local after = f.text:sub(f.toks[open].e + 1)
  local field = ('%sprivate static final Logger %s = LoggerFactory.getLogger(%s.class);'):format(indent, name, ty.name)
  local text = '\n\n' .. field

  if after:match('^%s*}') then
    text = '\n' .. field .. (after:match('^[ \t]*\n') and '' or '\n')
  elseif not after:match('^[ \t]*\n[ \t]*\n') then
    text = text .. '\n'
  end

  return {
    edits = { { s = f.toks[open].e + 1, e = f.toks[open].e + 1, text = text } },
    imports = M.IMPORTS,
    name = name,
  }
end

---The logger of the class that holds `pos`, with the edits that add it when it has none.
---@param f java-tools.concurrency.File
---@param pos integer
---@return { name: string, edits: table[], imports: string[] }|nil
function M.for_position(f, pos)
  local ty = M.top_type(f, pos)

  if not ty then
    return nil
  end

  f.loggers = f.loggers or {}

  if f.loggers[ty] == nil then
    local name = M.existing(ty)

    f.loggers[ty] = name and { name = name, edits = {}, imports = {} } or M.add(f, ty) or false
  end

  return f.loggers[ty] or nil
end

return M
