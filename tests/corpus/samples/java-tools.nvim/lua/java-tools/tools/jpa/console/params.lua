---@mod java-tools.tools.jpa.console.params query parameters
---
---@brief [[
---Finds the parameters of a JPQL query (`:title`, `?1`), gives them the types of the
---repository method that declares them, remembers what you typed per query, and turns the
---typed values into what the Hibernate helper binds.
---
---A blank value counts as missing. The word `null` binds NULL.
---@brief ]]

local scanner = require('java-tools.java.scanner')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.jpa.Param
---@field key string `:title` or `?1`.
---@field label string Shown in the form.
---@field name? string
---@field index? integer
---@field type? string Java type from the method signature.

-- Method arguments that shape the query result and are never bound as values.
local SPECIAL = { Pageable = true, Sort = true, Limit = true, ScrollPosition = true }

---Parameters of a JPQL text in order of first appearance. String literals are skipped.
---@param jpql string
---@return java-tools.jpa.Param[]
function M.of_jpql(jpql)
  local out, seen = {}, {}
  local quote
  local i = 1

  while i <= #jpql do
    local c = jpql:sub(i, i)

    if quote then
      quote = c ~= quote and quote or nil
    elseif c == "'" or c == '"' then
      quote = c
    elseif c == ':' and jpql:sub(i - 1, i - 1) ~= ':' then
      local name = jpql:match('^[%a_][%w_]*', i + 1)

      if name and not seen[':' .. name] then
        seen[':' .. name] = true
        out[#out + 1] = { key = ':' .. name, label = name, name = name }
      end
    elseif c == '?' then
      local digits = jpql:match('^%d+', i + 1)

      if digits and not seen['?' .. digits] then
        seen['?' .. digits] = true
        out[#out + 1] = { key = '?' .. digits, label = '?' .. digits, index = tonumber(digits) }
      end
    end

    i = i + 1
  end

  return out
end

---Method arguments that can be bound, as `{ name, type, bound_as }`.
---@param method java-tools.java.Method
---@return { name: string, type: string, bound_as: string }[]
local function arguments(method)
  local out = {}

  for _, p in ipairs(method.params) do
    local bound = p.name

    for _, ann in ipairs(p.annotations or {}) do
      if ann.name == 'Param' then
        bound = scanner.arg_string(ann) or bound
      end
    end

    out[#out + 1] = { name = p.name, type = p.type, bound_as = bound, special = SPECIAL[scanner.simple(p.type)] }
  end

  return out
end

---Gives parameters the types of the method that declares them: a named one by the
---argument or `@Param` that names it, a numbered one by its place in the signature.
---@param list java-tools.jpa.Param[]
---@param method java-tools.java.Method
---@return java-tools.jpa.Param[]
function M.typed(list, method)
  local args = arguments(method)

  for _, p in ipairs(list) do
    if p.name then
      for _, a in ipairs(args) do
        if a.bound_as == p.name then
          p.type = a.type
        end
      end
    elseif args[p.index] and not args[p.index].special then
      p.type = args[p.index].type
    end
  end

  return list
end

---Parameters of a derived query: one per value its criteria take, typed by the method
---arguments in order. Pageable, Sort and Limit arguments are not values.
---@param labels string[] One label per value, like `year` or `year (from)`.
---@param method java-tools.java.Method
---@return java-tools.jpa.Param[]
function M.positional(labels, method)
  local values = vim.tbl_filter(function(a)
    return not a.special
  end, arguments(method))
  local out = {}

  for i, label in ipairs(labels) do
    out[i] = { key = '?' .. i, label = label, index = i, type = values[i] and values[i].type }
  end

  return out
end

---@param root string
---@return string
local function file(root)
  return vim.fs.joinpath(
    vim.fn.stdpath('state') --[[@as string]],
    'java-tools',
    'jpa-console',
    vim.fn.sha256(root):sub(1, 16) .. '.json'
  )
end

---What was typed the last time this query ran.
---@param root string
---@param id string
---@return table<string, string>
function M.recall(root, id)
  return (util.json(util.read_file(file(root))) or {})[id] or {}
end

---Keeps the values of a query for its next run.
---@param root string
---@param id string
---@param values table<string, string>
function M.remember(root, id, values)
  local all = util.json(util.read_file(file(root))) or {}
  all[id] = values
  util.write_file(file(root), vim.json.encode(all), { private = true })
end

---Labels of the parameters that have no value.
---@param list java-tools.jpa.Param[]
---@param values table<string, string>
---@return string[]
function M.missing(list, values)
  local out = {}

  for _, p in ipairs(list) do
    if vim.trim(values[p.key] or '') == '' then
      out[#out + 1] = p.label
    end
  end

  return out
end

---The bindings the helper takes, from the typed values.
---@param list java-tools.jpa.Param[]
---@param values table<string, string>
---@return table[]
function M.bindings(list, values)
  local out = {}

  for _, p in ipairs(list) do
    local text = vim.trim(values[p.key] or '')

    out[#out + 1] = {
      name = p.name,
      index = p.index,
      type = p.type,
      value = text ~= 'null' and text or vim.NIL,
    }
  end

  return out
end

return M
