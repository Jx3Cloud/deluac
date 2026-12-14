---@mod java-tools.tools.spring.aop.joinpoints the methods Spring AOP could intercept
---
---@brief [[
---Every method of every bean, inherited ones included. Beans are the component
---classes, the types of @Bean methods resolved through the index, and classes an
---@Import registers. Aspects are never advised. The list is built once per index
---generation.
---@brief ]]

local scanner = require('java-tools.java.scanner')
local types = require('java-tools.tools.spring.aop.types')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.aop.JoinPoints
---@field list java-tools.aop.JoinPoint[]
---@field by_class table<table, java-tools.aop.JoinPoint[]> By the bean's class.

local cache = setmetatable({}, { __mode = 'k' }) ---@type table<table, java-tools.aop.JoinPoints>

---The methods of a class and of what it inherits, the nearest declaration first.
---@param model java-tools.index.Model
---@param entry java-tools.aop.Entry
---@return { entry: java-tools.aop.Entry, method: java-tools.java.Method }[]
local function methods_of(model, entry)
  local out, seen = {}, {}

  for _, a in ipairs(types.ancestors(model, entry).list) do
    for _, m in ipairs(a.entry and a.entry.type.methods or {}) do
      local key = m.name .. '/' .. #m.params

      if not m.constructor and not seen[key] then
        seen[key] = true
        out[#out + 1] = { entry = a.entry, method = m }
      end
    end
  end

  return out
end

---Classes some @Import names, which register them as beans wherever they are.
---@param model java-tools.index.Model
---@return table<string, boolean>
local function imported(model)
  local out = {}

  for _, list in pairs(model.types) do
    for _, e in ipairs(list) do
      local ann = scanner.find(e.type.annotations, 'Import')
      local text = ann and (scanner.arg_text(ann, 'value') or '')

      for name in (text or ''):gmatch('([%w_$]+)%.class') do
        out[name] = true
      end
    end
  end

  return out
end

---The class a bean has: its own for component beans, the declared return type of a
---@Bean method resolved through the index.
---@param model java-tools.index.Model
---@param bean java-tools.spring.Bean
---@return java-tools.aop.Entry|nil
local function class_of(model, bean)
  if bean.class then
    return types.entry(model, bean.class.qualified)
  end

  if bean.kind ~= 'Bean' then
    return nil
  end

  local file = require('java-tools.java.index').file(bean.path)
  local q = file and types.qualify(model, file, bean.type)

  return q and types.entry(model, q)
end

---@param model java-tools.index.Model
---@return java-tools.aop.JoinPoints
function M.of(model)
  if cache[model] then
    return cache[model]
  end

  local points = {}
  local done = {}
  local registered = imported(model)

  for _, bean in ipairs(require('java-tools.tools.spring.beans.graph').of(model).beans) do
    local entry = class_of(model, bean)
    local key = entry and (bean.kind == 'Bean' and (bean.name .. '@' .. bean.path) or entry.type)
    local reachable = bean.scanned ~= false or bean.kind == 'Bean' or (entry and registered[entry.type.name])

    if entry and reachable and not done[key] and not scanner.find(entry.type.annotations, 'Aspect') then
      done[key] = true

      for _, m in ipairs(methods_of(model, entry)) do
        points[#points + 1] = { bean = bean, entry = entry, decl = m.entry, method = m.method }
      end
    end
  end

  -- Classes that only an @Import registers aren't in the bean graph.
  for name in pairs(registered) do
    for _, entry in ipairs(model.types[name] or {}) do
      if not done[entry.type] and not scanner.find(entry.type.annotations, 'Aspect') then
        done[entry.type] = true
        local bean = { name = util.lower_first(name), type = name, kind = 'Import', path = entry.path }

        for _, m in ipairs(methods_of(model, entry)) do
          points[#points + 1] = { bean = bean, entry = entry, decl = m.entry, method = m.method }
        end
      end
    end
  end

  local by_class = {}

  for _, jp in ipairs(points) do
    by_class[jp.entry.type] = by_class[jp.entry.type] or {}
    table.insert(by_class[jp.entry.type], jp)
  end

  cache[model] = { list = points, by_class = by_class }

  return cache[model]
end

return M
