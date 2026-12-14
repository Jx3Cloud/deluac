---@mod java-tools.tools.spring.aop.pointcut.pattern type and name patterns
---
---@brief [[
---AspectJ's wildcards. `*` stands for any characters except a dot, `..` for any
---number of packages, and a trailing `+` for the type and its subtypes. A name with no
---wildcard and no dot is resolved through the imports of the file that wrote it, the
---others are compared with the qualified name. Generics are ignored.
---See https://eclipse.dev/aspectj/doc/released/progguide/semantics-pointcuts.html
---@brief ]]

local M = {}

---@class java-tools.aop.TypePattern
---@field text string As written, without `!`.
---@field body string Without generics, arrays and `+`.
---@field negated boolean
---@field any boolean Matches every type: `*` or `..`.
---@field subtypes boolean Ends in `+`.
---@field dims integer Array dimensions.
---@field annotation? java-tools.aop.TypePattern The annotation an annotated type pattern needs, like `@Service` in
---`@Service *`.
---@field literal boolean No wildcard.
---@field simple boolean A literal with no dot: resolved through imports.
---@field prefix string The literal start, up to the first wildcard.
---@field toks string[] Glob tokens: `*`, `..` or one character.
---@field memo? table<string, boolean> Answers given so far.
---@field lua? string Lua pattern for the same glob, when it has no `..`.
---@field s? integer
---@field e? integer

---@param body string
---@return string[]
local function tokens(body)
  local out = {}
  local i = 1

  while i <= #body do
    local two = body:sub(i, i + 1)

    if two == '..' then
      out[#out + 1] = '..'
      i = i + 2
    else
      out[#out + 1] = body:sub(i, i)
      i = i + 1
    end
  end

  return out
end

---Why a type pattern is malformed, or nil.
---@param text string
---@return string|nil
function M.problem(text)
  local body = text:gsub('<.*>', ''):gsub('%[%]', ''):gsub('%.%.%.$', '')

  if body == '' then
    return 'The type pattern is empty'
  elseif body:find('+', 1, true) and not body:match('^[^+]+%+$') then
    return "'+' only goes at the end of a type pattern"
  elseif body:match('[^.]%.$') or body:match('^%.[^.]') or body:find('...', 1, true) then
    return 'The dots in the type pattern are misplaced'
  elseif body:find('[@?]') then
    return 'A type pattern is made of names and the wildcards *, .. and +'
  end
end

---@param text string
---@param negated? boolean
---@return java-tools.aop.TypePattern
function M.compile(text, negated)
  local dims = 0
  local body = text:gsub('<.*>', '')

  if body:match('%.%.%.$') then
    dims = 1
    body = body:sub(1, -4)
  end

  while body:match('%[%]$') do
    dims = dims + 1
    body = body:sub(1, -3)
  end

  local subtypes = body:sub(-1) == '+'
  body = subtypes and body:sub(1, -2) or body

  local first = body:find('*', 1, true)
  local dots = body:find('..', 1, true)
  local wild = first or dots
  local prefix = wild and body:sub(1, wild - 1) or body

  local lua
  if wild and not dots then
    lua = '^' .. body:gsub('[%^%$%(%)%%%.%[%]%+%-%?]', '%%%0'):gsub('%*', '[^.]*') .. '$'
  end

  return {
    text = text,
    body = body,
    negated = negated or false,
    any = body == '*' or body == '..',
    subtypes = subtypes,
    dims = dims,
    literal = wild == nil,
    simple = wild == nil and not body:find('.', 1, true),
    prefix = prefix,
    toks = tokens(body),
    lua = lua,
  }
end

---Whether the glob tokens match `name` completely.
---@param toks string[]
---@param name string
---@return boolean
function M.glob(toks, name)
  local seen = {}

  local function at(ti, ni)
    local key = ti * 100000 + ni

    if seen[key] ~= nil then
      return seen[key]
    end

    local ok = false
    local t = toks[ti]

    if not t then
      ok = ni > #name
    elseif t == '*' then
      local j = ni

      while j <= #name + 1 do
        if at(ti + 1, j) then
          ok = true
          break
        end

        if name:sub(j, j) == '.' or j > #name then
          break
        end

        j = j + 1
      end
    elseif t == '..' then
      if ni == 1 and at(ti + 1, 1) then
        ok = true
      elseif name:sub(ni, ni) == '.' then
        -- `a..b` also covers `a.b`, and any packages between.
        for k = ni, #name do
          if name:sub(k, k) == '.' and at(ti + 1, k + 1) then
            ok = true
            break
          end
        end
      end
    else
      ok = name:sub(ni, ni) == t and at(ti + 1, ni + 1)
    end

    seen[key] = ok

    return ok
  end

  return at(1, 1)
end

---Whether a pattern accepts a qualified name, ignoring `+` and arrays.
---@param p java-tools.aop.TypePattern
---@param qualified string
---@return boolean
function M.accepts(p, qualified)
  if p.any then
    return true
  elseif p.literal then
    return p.body == qualified
  end

  p.memo = p.memo or {}

  if p.memo[qualified] == nil then
    p.memo[qualified] = p.lua and qualified:find(p.lua) ~= nil or (not p.lua and M.glob(p.toks, qualified))
  end

  return p.memo[qualified]
end

return M
