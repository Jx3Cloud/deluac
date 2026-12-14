---@mod java-tools.tools.spring.aop.facts aspects, advice and named pointcuts
---
---@brief [[
---Finds every advice method and @Pointcut method in the project index, with the
---pointcut expression each one carries. The expressions are parsed when something
---asks, and the lot is kept until the index changes.
---@brief ]]

local literals = require('java-tools.java.literals')
local parser = require('java-tools.tools.spring.aop.pointcut.parser')
local scanner = require('java-tools.java.scanner')
local types = require('java-tools.tools.spring.aop.types')

local M = {}

---@class java-tools.aop.Advice
---@field kind string Before, After, AfterReturning, AfterThrowing, Around or Pointcut.
---@field ann java-tools.java.Annotation
---@field method java-tools.java.Method
---@field entry java-tools.aop.Entry The class it is in.
---@field aspect boolean The class is an @Aspect.
---@field label string Like `LoggingAspect.around`.
---@field strings? java-tools.java.Token[] The expression's string literals.
---@field text? string
---@field attr? string The attribute the expression is in.
---@field parsed boolean
---@field ast? java-tools.aop.Node
---@field err? java-tools.aop.Error

---@class java-tools.aop.Facts
---@field advices java-tools.aop.Advice[] Advice and @Pointcut methods, in file order.
---@field pointcuts table<table, table<string, java-tools.aop.Advice>> By class, then method name.

M.ADVICE = { Before = true, After = true, AfterReturning = true, AfterThrowing = true, Around = true }

local cache = setmetatable({}, { __mode = 'k' }) ---@type table<table, java-tools.aop.Facts>

---@param ann java-tools.java.Annotation
---@return string|nil attr, java-tools.java.Token[]|nil strings
local function expression(ann)
  for _, attr in ipairs { 'pointcut', 'value' } do
    local found = literals.attribute(ann, attr)[1]

    if found then
      return attr, found
    end
  end
end

---@param model java-tools.index.Model
---@return java-tools.aop.Facts
function M.of(model)
  if cache[model] then
    return cache[model]
  end

  local facts = { advices = {}, pointcuts = {} }
  cache[model] = facts

  for _, list in pairs(model.types) do
    for _, entry in ipairs(list) do
      local aspect = scanner.find(entry.type.annotations, 'Aspect') ~= nil

      for _, method in ipairs(entry.type.methods) do
        for _, ann in ipairs(method.annotations) do
          if ann.name == 'Pointcut' or (aspect and M.ADVICE[ann.name]) then
            local attr, strings = expression(ann)

            local advice = {
              kind = ann.name,
              ann = ann,
              method = method,
              entry = entry,
              aspect = aspect,
              label = entry.type.name .. '.' .. method.name,
              strings = strings,
              text = strings and literals.text(strings),
              attr = attr,
              parsed = false,
            }

            table.insert(facts.advices, advice)

            if ann.name == 'Pointcut' then
              facts.pointcuts[entry.type] = facts.pointcuts[entry.type] or {}
              facts.pointcuts[entry.type][method.name] = advice
            end
          end
        end
      end
    end
  end

  table.sort(facts.advices, function(a, b)
    if a.entry.path ~= b.entry.path then
      return a.entry.path < b.entry.path
    end

    return a.method.row < b.method.row
  end)

  return facts
end

---The parsed expression of an advice, parsed once.
---@param advice java-tools.aop.Advice
---@return java-tools.aop.Node|nil, java-tools.aop.Error|nil
function M.parse(advice)
  if not advice.parsed then
    advice.parsed = true

    if advice.text then
      advice.ast, advice.err = parser.parse(advice.text)
    end
  end

  return advice.ast, advice.err
end

---The @Pointcut method a reference names, from inside `from`.
---@param model java-tools.index.Model
---@param facts java-tools.aop.Facts
---@param from java-tools.aop.Entry The class that writes the reference.
---@param name string `service`, `Pointcuts.service` or `com.shop.Pointcuts.service`.
---@return java-tools.aop.Advice|nil found, 'ok'|'missing'|'unknown' status Unknown when it may be in a library.
function M.resolve(model, facts, from, name)
  local class, method = name:match('^(.*)%.([^.]+)$')
  local entry = from

  if class then
    local q = types.qualify(model, from.file, class)
    entry = q and types.entry(model, q)

    if not entry then
      return nil, 'unknown'
    end
  else
    method = name
  end

  local ancestors = types.ancestors(model, entry)

  for _, a in ipairs(ancestors.list) do
    local found = a.entry and facts.pointcuts[a.entry.type] and facts.pointcuts[a.entry.type][method]

    if found then
      return found, 'ok'
    end
  end

  return nil, ancestors.open and 'unknown' or 'missing'
end

return M
