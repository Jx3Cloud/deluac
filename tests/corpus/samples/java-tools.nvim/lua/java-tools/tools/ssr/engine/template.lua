---@mod java-tools.tools.ssr.engine.template template parsing
---
---@brief [[
---Reads a template into literal tokens and variables, with their kinds, counts and
---constraints. See |java-tools.tools.ssr.engine| for the syntax.
---@brief ]]

local scanner = require('java-tools.java.scanner')

local M = {}

---@class java-tools.ssr.Var
---@field name string
---@field kind 'expr'|'ident'|'type'|'mods'|'stmts'|'any'
---@field min integer
---@field max integer
---@field regex? any compiled vim.regex
---@field notregex? any
---@field type? string regex on the type, checked later
---@field explicit_kind boolean

---@class java-tools.ssr.Pattern
---@field items ({ lit: java-tools.java.Token }|{ var: java-tools.ssr.Var })[]
---@field vars table<string, java-tools.ssr.Var>
---@field source string The template as written.

---@alias java-tools.ssr.Constraint {
---  regex?: string,
---  ['not']?: string,
---  count?: integer[],
---  kind?: string,
---  type?: string
---}

local INLINE = '%$([%a_][%w_]*)(:?[%a]*)([%*%+%?]?)%$'

---Strips the inline kinds and counts, giving plain `$x$` variables.
---@param text string
---@return string plain, table<string, { kind?: string, q?: string }>
function M.strip(text)
  local info = {}

  local plain = text:gsub(INLINE, function(name, kind, q)
    local i = info[name] or {}

    if kind ~= '' then
      i.kind = kind:sub(2)
    end

    if q ~= '' then
      i.q = q
    end

    info[name] = i

    return '$' .. name .. '$'
  end)

  return plain, info
end

local function compile(re)
  if not re or re == '' then
    return nil
  end

  local ok, r = pcall(vim.regex, re)

  if not ok then
    error(('bad regex %q: %s'):format(re, r))
  end

  return r
end

---Parses a template.
---@param text string
---@param constraints? table<string, java-tools.ssr.Constraint>
---@return java-tools.ssr.Pattern
function M.parse(text, constraints)
  constraints = constraints or {}
  local plain, info = M.strip(text)
  local toks = scanner.tokenize(plain)
  local items = {}
  local vars = {}

  for _, t in ipairs(toks) do
    local name = t.t == 'ident' and t.v:match('^%$([%a_][%w_]*)%$$')

    if name then
      local v = vars[name]

      if not v then
        local c = constraints[name] or {}
        local i = info[name] or {}
        local kind = c.kind or i.kind
        v = {
          name = name,
          kind = kind or 'expr',
          explicit_kind = kind ~= nil,
          min = 1,
          max = 1,
          regex = compile(c.regex),
          notregex = compile(c['not']),
          type = c.type,
          q = i.q,
          count = c.count,
        }
        vars[name] = v
      end

      items[#items + 1] = { var = v }
    else
      items[#items + 1] = { lit = t }
    end
  end

  -- A variable alone between braces is statements.
  for idx, item in ipairs(items) do
    local v = item.var

    if v and not v.explicit_kind then
      local prev, next = items[idx - 1], items[idx + 1]
      local pv = prev and prev.lit and prev.lit.v
      local nv = next and next.lit and next.lit.v

      if (pv == '{' or pv == ';' or pv == '}') and nv == '}' then
        v.kind = 'stmts'
      end
    end
  end

  for _, v in pairs(vars) do
    local default_min = (v.kind == 'stmts' or v.kind == 'mods') and 0 or 1
    local default_max = (v.kind == 'stmts' or v.kind == 'mods' or v.kind == 'any') and math.huge or 1
    v.min, v.max = default_min, default_max

    if v.q == '*' then
      v.min, v.max = 0, math.huge
    elseif v.q == '+' then
      v.min, v.max = 1, math.huge
    elseif v.q == '?' then
      v.min, v.max = 0, 1
    end

    if v.count then
      v.min = v.count[1] or v.min
      v.max = v.count[2] or math.huge
    end

    v.q, v.count = nil, nil
  end

  if #items == 0 then
    error('the template is empty')
  end

  return { items = items, vars = vars, source = text }
end

return M
