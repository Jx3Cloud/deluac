---@mod java-tools.tools.spring.aop.hover hover on pointcuts and advised methods
---
---@brief [[
---Over a pointcut string it says what the designator under the cursor means and how
---many methods the whole pointcut applies to, with a few of them. Over an advised
---method it names the advice that applies.
---@brief ]]

local env_mod = require('java-tools.tools.spring.aop.env')
local facts_mod = require('java-tools.tools.spring.aop.facts')
local literals = require('java-tools.java.literals')
local lsputil = require('java-tools.java.lsputil')
local match = require('java-tools.tools.spring.aop.match')
local navigate = require('java-tools.tools.spring.aop.navigate')
local parser = require('java-tools.tools.spring.aop.pointcut.parser')

local M = {}

local LISTED = 5

local MEANING = {
  execution = 'Matches the execution of methods by modifiers, return type, declaring type, name, parameters and '
    .. 'exceptions.',
  within = 'Matches methods declared in the types of the pattern. `..` covers sub-packages, and `+` the subtypes.',
  this = 'Matches when the proxy is an instance of the type. With a parameter name, it binds the proxy to it.',
  target = 'Matches when the bean behind the proxy is an instance of the type. With a parameter name, it binds the '
    .. 'bean.',
  args = 'Matches when the arguments are instances of the types at run time. With names, it binds them.',
  ['@annotation'] = 'Matches methods that carry the annotation. With a parameter name, it binds the annotation.',
  ['@within'] = 'Matches methods of classes that carry the annotation.',
  ['@target'] = 'Matches methods of beans whose class carries the annotation.',
  ['@args'] = 'Matches when the classes of the arguments carry the annotations.',
  bean = 'Matches the beans with this name. `*` is a wildcard.',
}

---@param advice java-tools.aop.Advice
---@param env java-tools.aop.Env
---@return string
local function summary(env, advice)
  local result = match.run(env.model, advice)
  local sure = vim.tbl_filter(function(h)
    return not h.maybe
  end, result.hits)
  local lines = {}

  if #result.hits == 0 then
    lines[1] = result.foreign and 'No method of a bean in the project matches. Types from libraries can not be checked.'
      or 'No method of a bean in the project matches.'

    return table.concat(lines, '\n')
  end

  lines[1] = ('Matches %d %s of Spring beans'):format(#sure, #sure == 1 and 'method' or 'methods')

  if #result.hits > #sure then
    lines[1] = lines[1] .. (', and %d more may match at run time'):format(#result.hits - #sure)
  end

  lines[1] = lines[1] .. '.'

  for i, hit in ipairs(result.hits) do
    if i > LISTED then
      lines[#lines + 1] = ('- and %d more'):format(#result.hits - LISTED)
      break
    end

    lines[#lines + 1] = ('- `%s`'):format(navigate.signature(hit.jp))
  end

  return table.concat(lines, '\n')
end

---@param env java-tools.aop.Env
---@param site java-tools.aop.Site
---@param pos integer
---@return string|nil
local function pointcut(env, site, pos)
  local ast, err = facts_mod.parse(site.advice)

  if err then
    return err.message
  end

  local parts = {}
  local at = literals.offset(site.strings, pos)

  parser.walk(ast, function(node)
    if node.k == 'des' and node.name_s and at >= node.name_s and at <= node.name_e + 1 then
      parts[1] = ('**%s**: %s'):format(node.name, MEANING[node.name])
    elseif node.k == 'ref' and at >= node.name_s and at <= node.name_e + 1 then
      local found = facts_mod.resolve(env.model, env.facts, site.advice.entry, node.name)
      parts[1] = found and ('**%s()** is `%s`'):format(node.name, found.text or '') or nil
    end
  end)

  parts[#parts + 1] = summary(env, site.advice)

  return table.concat(parts, '\n\n')
end

---The advice that applies to the method whose name is under the cursor.
---@param env java-tools.aop.Env
---@param ctx java-tools.server.Ctx
---@return string|nil
local function method(env, ctx)
  for _, item in ipairs(navigate.advised_methods(env)) do
    local m = item.method

    if m.row == ctx.row and ctx.col >= m.col and ctx.col <= m.col + #m.name then
      local lines = { ('`%s` is advised by:'):format(m.name), '' }

      for _, b in ipairs(item.by) do
        lines[#lines + 1] = ('- `%s` (@%s)%s'):format(
          b.advice.label,
          b.advice.kind,
          b.maybe and ', may apply at run time' or ''
        )
      end

      return table.concat(lines, '\n')
    end
  end
end

---@param ctx java-tools.server.Ctx
---@return string|nil
function M.hover(ctx)
  local env = env_mod.of(ctx)

  if not env then
    return nil
  end

  local pos = lsputil.cursor_offset(ctx, ctx.starts)
  local site = env_mod.site(env, pos)

  if site and (site.attr == 'value' or site.attr == 'pointcut') then
    return pointcut(env, site, pos)
  end

  return method(env, ctx)
end

return M
