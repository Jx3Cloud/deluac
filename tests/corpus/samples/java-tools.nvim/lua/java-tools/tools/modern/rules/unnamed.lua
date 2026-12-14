---@mod java-tools.tools.modern.rules.unnamed unnamed variables
---
---@brief [[
---A catch parameter or a lambda parameter that is never used can be written `_`
---(Java 22, JEP 456, a preview in 21 as JEP 443):
---
---  `catch (NumberFormatException e) { return 0; }` becomes `catch (NumberFormatException _)`.
---  `(key, value) -> value.length()` becomes `(_, value) -> value.length()`.
---
---A name is unused when it never appears in the body, nested lambdas and classes included.
---Method parameters are never touched, because a method can't have unnamed parameters.
---Switch cases are not lambdas, so `case A ->` and `case Point(int x, int y) ->` are left
---alone. On Java 21 this only counts when the build enables preview.
---@brief ]]

local code = require('java-tools.tools.modern.code')
local facts = require('java-tools.tools.modern.facts')

local M = {}

---Whether the identifier `name` appears between tokens `a` and `b`.
---@param f java-tools.concurrency.File
---@param name string
---@param a integer
---@param b integer
---@return boolean
local function appears(f, name, a, b)
  for _, i in ipairs(f:positions(name)) do
    if i > a and i < b then
      return true
    end
  end

  return false
end

---A hint that turns the parameter at token `i` into `_`.
---@param f java-tools.concurrency.File
---@param i integer
---@param what string
---@return table
local function unnamed(f, i, what)
  local message = ('The %s %s is never used. Java can name it _ to say so.'):format(what, f.toks[i].v)

  return code.hint(f, i, i, 'unnamed-variable', message, {
    title = 'Rename to _',
    edits = { f:replace(i, i, '_') },
  })
end

---The unused catch parameter of the `catch` at token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@return table|nil
local function catch(f, k)
  local close = f:is(k + 1, '(') and f:pair(k + 1)
  local name = close and f:name(close - 1)
  local body = close and f:is(close + 1, '{') and f:pair(close + 1)

  if name and name ~= '_' and body and not appears(f, name, close + 1, body) then
    return unnamed(f, close - 1, 'catch parameter')
  end
end

---The last token of the body of the lambda whose arrow is token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@return integer|nil
local function body_end(f, k)
  if f:is(k + 1, '{') then
    return f:pair(k + 1)
  end

  local i = k + 1

  while i <= #f.toks do
    local t = f.toks[i]

    if t.t == 'op' and (t.v == '(' or t.v == '[' or t.v == '{') and f:pair(i) then
      i = f:pair(i)
    elseif t.t == 'op' and (t.v == ',' or t.v == ')' or t.v == ']' or t.v == '}' or t.v == ';') then
      return i
    end

    i = i + 1
  end
end

---Whether the single name before the arrow at token `k` is the end of a case label.
---@param f java-tools.concurrency.File
---@param k integer
---@return boolean
local function in_case(f, k)
  local i = k - 1

  while i >= 1 do
    local t = f.toks[i]

    if t.t == 'ident' and t.v == 'case' then
      return true
    elseif
      not (t.t == 'ident' or t.t == 'number' or t.t == 'string' or t.t == 'char' or f:is(i, ',') or f:is(i, '.'))
    then
      return false
    end

    i = i - 1
  end

  return false
end

---The tokens of the parameters of the lambda whose arrow is token `k`, with where they are
---declared: a bare name, or the last token of a typed parameter.
---@param f java-tools.concurrency.File
---@param k integer
---@return integer[]
local function lambda_params(f, k)
  if f:is(k - 1, ')') then
    local open = f:pair(k - 1)
    local before = open and f:name(open - 1)

    if not open or before and before ~= 'return' and before ~= 'yield' then
      return {}
    end

    local out = {}

    for _, arg in ipairs(f:args(open)) do
      if arg[1] == arg[2] or arg[2] > arg[1] and f:name(arg[2]) then
        out[#out + 1] = arg[2]
      end
    end

    return out
  end

  local name = f:name(k - 1)

  return name and name ~= 'default' and not in_case(f, k - 1) and { k - 1 } or {}
end

---The unused parameters of the lambda whose arrow is token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@return table[]
local function lambda(f, k)
  local out = {}
  local last = body_end(f, k)

  for _, i in ipairs(last and lambda_params(f, k) or {}) do
    local name = f:name(i)

    if name and name ~= '_' and not appears(f, name, k, last) then
      out[#out + 1] = unnamed(f, i, 'lambda parameter')
    end
  end

  return out
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not facts.supported('unnamed', f.major, f.preview) then
    return out
  end

  for k, t in ipairs(f.toks) do
    if t.t == 'ident' and t.v == 'catch' then
      out[#out + 1] = catch(f, k) or nil
    elseif t.t == 'op' and t.v == '->' then
      vim.list_extend(out, lambda(f, k))
    end
  end

  return out
end

return M
