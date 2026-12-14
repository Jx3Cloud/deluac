---@mod java-tools.tools.spring.aop.inspect pointcut inspections
---
---@brief [[
---Checks every pointcut string of a file. A syntax error is reported where it is, a
---named pointcut that doesn't exist is an error, and a pointcut that matches nothing
---is a warning, but only when each part of it could be read from the project's
---sources. A pointcut that only reaches methods proxies can't intercept is a warning
---too. The structure of the advice is checked in `advice`.
---@brief ]]

local literals = require('java-tools.java.literals')
local match = require('java-tools.tools.spring.aop.match')
local parser = require('java-tools.tools.spring.aop.pointcut.parser')
local facts_mod = require('java-tools.tools.spring.aop.facts')

local M = {}

local severity = vim.diagnostic.severity

---@class java-tools.aop.Problem
---@field s integer 1-based buffer offset.
---@field e integer Last byte, inclusive.
---@field severity integer
---@field message string
---@field code string
---@field fix? { title: string, edits: { s: integer, e: integer, text: string }[], imports?: string[] }

-- Packages that moved from javax to jakarta with Jakarta EE 9.
local MOVED =
  { transaction = true, persistence = true, validation = true, inject = true, servlet = true, jms = true, mail = true }

---@param advice java-tools.aop.Advice
---@param s integer Offset in the expression.
---@param e integer
---@return integer, integer
local function span(advice, s, e)
  return literals.to_buffer(advice.strings, s), literals.to_buffer(advice.strings, e)
end

---A problem in `advice`'s expression between two offsets of it.
---@param advice java-tools.aop.Advice
---@param s integer
---@param e integer
---@param extra table
---@return java-tools.aop.Problem
local function problem(advice, s, e, extra)
  local bs, be = span(advice, s, e)

  return vim.tbl_extend('force', { s = bs, e = be }, extra)
end

---The annotation type a javax or jakarta name should use in this project.
---@param name string
---@param jakarta boolean
---@return string|nil
local function moved(name, jakarta)
  local from, area, rest = name:match('^(%a+)%.(%a+)%.(.+)$')

  if (from == 'javax' and jakarta or from == 'jakarta' and not jakarta) and MOVED[area] then
    return (jakarta and 'jakarta.' or 'javax.') .. area .. '.' .. rest
  end
end

---Problems in the names a pointcut uses: references that don't exist, and annotations
---from the other javax or jakarta world.
---@param env java-tools.aop.Env
---@param advice java-tools.aop.Advice
---@param ast java-tools.aop.Node
---@param jakarta boolean
---@return java-tools.aop.Problem[]
local function names(env, advice, ast, jakarta)
  local out = {}

  parser.walk(ast, function(node)
    if node.k == 'ref' then
      local found, status = facts_mod.resolve(env.model, env.facts, advice.entry, node.name)

      if not found and status == 'missing' then
        local class = node.name:match('^(.*)%.[^.]+$') or advice.entry.type.name

        out[#out + 1] = problem(advice, node.name_s, node.name_e, {
          severity = severity.ERROR,
          code = 'aop.unknown-pointcut',
          message = ('No @Pointcut method %s() in %s'):format(node.name:match('([^.]+)$'), class),
        })
      end
    elseif node.k == 'des' and node.arg and node.name:sub(1, 1) == '@' then
      local fixed = moved(node.arg.body, jakarta)

      if fixed then
        local bs, be = span(advice, node.arg.s, node.arg.e)

        out[#out + 1] = {
          s = bs,
          e = be,
          severity = severity.WARN,
          code = 'aop.namespace',
          message = ('This project uses %s, so %s never matches'):format(fixed, node.arg.body),
          fix = { title = 'Use ' .. fixed, edits = { { s = bs, e = be + 1, text = fixed } } },
        }
      end
    end
  end)

  return out
end

---@param method java-tools.java.Method
---@return string
local function describe(method)
  local what = method.modifiers.private and 'private' or method.modifiers.static and 'static' or 'final'

  return ('%s() is %s'):format(method.name, what)
end

---Methods of one class a pointcut reaches, grouped, when none of them can be intercepted.
---@param result java-tools.aop.Result
---@return java-tools.aop.Problem[]
local function proxies(result)
  local out = {}
  local by_class, order = {}, {}

  for _, hit in ipairs(result.hits) do
    local t = hit.jp.entry.type

    if not by_class[t] then
      by_class[t] = { certain = true, blocked = {}, total = 0 }
      table.insert(order, t)
    end

    local group = by_class[t]
    local m = hit.jp.method.modifiers

    group.certain = group.certain and not hit.maybe
    group.blocked[#group.blocked + 1] = (m.private or m.static or m.final) and describe(hit.jp.method) or false
    group.total = group.total + 1
  end

  for _, t in ipairs(order) do
    local group = by_class[t]
    local blocked = vim.tbl_filter(function(b)
      return b
    end, group.blocked)

    if group.certain and t.modifiers.final then
      out[#out + 1] = {
        severity = severity.WARN,
        code = 'aop.final-class',
        message = ("%s is final, so Spring can't subclass it for a proxy and the advice can't run"):format(t.name),
      }
    elseif group.certain and #blocked == group.total then
      out[#out + 1] = {
        severity = severity.WARN,
        code = 'aop.not-interceptable',
        message = (
          "It only reaches methods of %s that proxies can't "
          .. 'intercept (%s), so the advice never runs there'
        ):format(t.name, table.concat(blocked, ', ')),
      }
    end
  end

  return out
end

---@param env java-tools.aop.Env
---@return java-tools.aop.Problem[]
function M.expressions(env)
  local out = {}
  local jakarta = require('java-tools.core.project').get(env.ctx.root).versions.jakarta == true

  for _, advice in ipairs(env.here) do
    if advice.text then
      local ast, err = facts_mod.parse(advice)

      if err then
        out[#out + 1] =
          problem(advice, err.s, err.e, { severity = severity.ERROR, code = 'aop.syntax', message = err.message })
      elseif ast then
        vim.list_extend(out, names(env, advice, ast, jakarta))

        if advice.kind ~= 'Pointcut' then
          local result = match.run(env.model, advice)

          if result.total > 0 and not result.foreign and #result.hits == 0 then
            out[#out + 1] = problem(advice, 1, #advice.text, {
              severity = severity.WARN,
              code = 'aop.matches-nothing',
              message = 'This pointcut matches no method of a Spring bean in the project',
            })
          end

          for _, p in ipairs(proxies(result)) do
            out[#out + 1] = vim.tbl_extend('force', problem(advice, 1, #advice.text, {}), p)
          end
        end
      end
    end
  end

  return out
end

return M
