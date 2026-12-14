---@mod java-tools.tools.spring.thymeleaf.types model attribute types
---
---@brief [[
---Works out the Java type behind a template expression, so `${books}` in a th:each
---completes Book's properties. It follows what controllers put in the model through
---parameters, fields, local variables, service and repository calls (declared return
---types, and Spring Data's own methods), and unwraps List, Set, Page, Slice, Stream,
---Optional, Mono and Flux.
---@brief ]]

local scanner = require('java-tools.java.scanner')
local util = require('java-tools.core.util')

local M = {}

-- Properties templates read off Spring Data's Page and Slice through their getters.
-- `E` stands for the element type.
local PAGE = {
  content = 'List<E>',
  number = 'int',
  size = 'int',
  numberOfElements = 'int',
  totalPages = 'int',
  totalElements = 'long',
  first = 'boolean',
  last = 'boolean',
  empty = 'boolean',
  sort = 'Sort',
  pageable = 'Pageable',
}

local LIBRARY = {
  Page = PAGE,
  Slice = vim.tbl_extend('force', PAGE, { totalPages = false, totalElements = false }),
}

---Properties of a library wrapper like `Page<Book>`, with their types, or nil when
---it isn't one.
---@param ty string
---@return table<string, string>|nil
local function library(ty)
  local raw, args = scanner.type_args(ty)
  local props = LIBRARY[scanner.simple(raw)]

  if not props or not args[1] then
    return nil
  end

  local out = {}
  local element = scanner.simple(args[1])

  for name, t in pairs(props) do
    if t then
      out[name] = (t:gsub('%f[%w]E%f[^%w]', element))
    end
  end

  return out
end

---The type of a property read off a library wrapper: `${page.content}`, `${page.totalPages}`.
---@param ty string
---@param prop string
---@return string|nil
function M.library_property(ty, prop)
  local props = library(ty)
  return props and props[prop]
end

---Return types of the methods Spring Data repositories inherit, for an entity.
---@param call string
---@param entity string
---@param argc integer
---@return string|nil
local function inherited(call, entity, argc)
  if call == 'findAll' then
    return argc > 0 and ('Page<' .. entity .. '>') or ('List<' .. entity .. '>')
  elseif call == 'findAllById' then
    return 'List<' .. entity .. '>'
  elseif call == 'findById' then
    return 'Optional<' .. entity .. '>'
  elseif call == 'getReferenceById' or call == 'getById' or call == 'save' or call == 'saveAndFlush' then
    return entity
  elseif call == 'count' then
    return 'long'
  elseif call == 'existsById' then
    return 'boolean'
  end
end

---Declared return type of `call` on a type of the project, through its supertypes.
---@param model java-tools.index.Model
---@param ty string
---@param call string
---@return string|nil
local function declared_return(model, ty, call)
  local seen = {}
  local queue = { scanner.simple(ty) }

  while #queue > 0 do
    local cur = table.remove(queue, 1)

    if not seen[cur] then
      seen[cur] = true

      for _, entry in ipairs(model.types[cur] or {}) do
        for _, m in ipairs(entry.type.methods) do
          if m.name == call and m.type then
            return m.type
          end
        end

        for _, p in ipairs(vim.list_extend(vim.list_slice(entry.type.extends), entry.type.implements)) do
          table.insert(queue, scanner.simple(p))
        end
      end
    end
  end
end

---Type of `receiver.call(...)` where the receiver has a type of the project.
---@param model java-tools.index.Model
---@param receiver_type string
---@param call string
---@param argc integer
---@return string|nil
local function call_type(model, receiver_type, call, argc)
  local own = declared_return(model, receiver_type, call)

  if own then
    return own
  end

  for _, r in ipairs(model.repositories) do
    if r.type.name == scanner.simple(receiver_type) and r.entity then
      return inherited(call, r.entity, argc)
    end
  end
end

---A local variable's declared type inside a method body, from the file text.
---@param path string
---@param meth java-tools.java.Method
---@param name string
---@return string|nil type, string|nil initializer
local function local_type(path, meth, name)
  if not meth.body_s or not meth.body_e then
    return nil
  end

  local text = util.file_text(path)
  local body = text and text:sub(meth.body_s, meth.body_e)

  if not body then
    return nil
  end

  local ty, init = body:match('([%w_.<>,%[%]?%s]-)%s+' .. util.pesc(name) .. '%s*=%s*([^;]+);')

  if not ty then
    return nil
  end

  -- The capture can start on an earlier line; the declaration is on the last one.
  ty = vim.trim(vim.trim(ty):match('([^\n]*)$'):gsub('^final%s+', ''))

  if ty == '' or ty == 'else' or ty == 'return' then
    return nil
  end

  return ty, init
end

---Type of an expression a controller passes to the model.
---@param root string
---@param meth java-tools.java.Method
---@param expr string|nil
---@param owner java-tools.java.Type|nil The controller.
---@param path string|nil The controller's file.
---@param depth? integer
---@return string|nil
function M.guess(root, meth, expr, owner, path, depth)
  depth = depth or 0
  expr = vim.trim((expr or ''):gsub('%s*([%.%(%),])%s*', '%1'))

  if expr == '' or depth > 3 then
    return nil
  end

  local model = require('java-tools.java.index').model(root)

  local new = expr:match('^new%s+([%w_.<>]+)')

  if new then
    return new
  end

  for _, p in ipairs(meth.params) do
    if p.name == expr then
      return p.type
    end
  end

  for _, f in ipairs(owner and owner.fields or {}) do
    if f.name == expr then
      return f.type
    end
  end

  if expr:match('^[%w_]+$') and path then
    local ty, init = local_type(path, meth, expr)

    if ty == 'var' then
      return M.guess(root, meth, init, owner, path, depth + 1)
    end

    if ty then
      return ty
    end
  end

  -- receiver.call(args), then any chained .orElseThrow() / .getContent() / .toList()
  local receiver, call, args, rest = expr:match('^([%w_]+)%.([%w_]+)(%b())(.*)$')

  if receiver and owner then
    local receiver_type

    for _, f in ipairs(owner.fields) do
      if f.name == receiver then
        receiver_type = f.type
      end
    end

    for _, p in ipairs(meth.params) do
      if p.name == receiver then
        receiver_type = p.type
      end
    end

    if receiver_type then
      local argc = args == '()' and 0 or select(2, args:gsub(',', '')) + 1
      local ty = call_type(model, receiver_type, call, argc)

      for chained in (rest or ''):gmatch('%.([%w_]+)%b()') do
        if not ty then
          break
        end

        if chained == 'orElseThrow' or chained == 'orElse' or chained == 'get' or chained == 'block' then
          ty = scanner.element(ty)
        elseif chained == 'getContent' or chained == 'toList' or chained == 'collectList' then
          ty = 'List<' .. scanner.element(ty) .. '>'
        else
          ty = declared_return(model, ty, chained)
        end
      end

      return ty
    end
  end
end

---Properties a template can read off a type: record components, getters and public
---fields, its supertypes' included, see |java-tools.java.properties|. A Page or Slice
---lists its own.
---@param root string
---@param ty string
---@return { name: string, type: string, path?: string, row?: integer, col?: integer }[]
function M.properties(root, ty)
  local wrapper = library(ty)

  if wrapper then
    local out = {}

    for name, t in pairs(wrapper) do
      table.insert(out, { name = name, type = t })
    end

    table.sort(out, function(a, b)
      return a.name < b.name
    end)

    return out
  end

  -- What a template reads: getters and public fields, the way Spring's expressions do.
  local model = require('java-tools.java.index').model(root)
  local properties = require('java-tools.java.properties')
  local entry = properties.resolve(model, ty)

  return entry and properties.read(model, entry) or {}
end

return M
