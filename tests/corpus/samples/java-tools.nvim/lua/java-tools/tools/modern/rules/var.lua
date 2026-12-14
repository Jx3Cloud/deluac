---@mod java-tools.tools.modern.rules.var var for locals whose type is obvious
---
---@brief [[
---A local variable whose type the right side already states can say `var` (Java 10).
---Off unless `tools.modern.var = true`, because many teams read the written type as
---documentation. The right side has to be one of:
---
---  `new Foo(...)` where the declared type is the same `Foo`, written the same way, so a
---  diamond or a different declared type, which would change the variable's type, is out
---  a cast `(Foo) expr` to the declared plain type, over a name, a call chain or a literal
---  a literal of the declared type: `int n = 1`, `long n = 1L`, `String s = "a"` and so on
---
---It is only a hint and is not part of the whole-file fix.
---@brief ]]

local code = require('java-tools.tools.modern.code')
local facts = require('java-tools.tools.modern.facts')

local M = {}

---The Java type of a literal token, nil when it is not one with an obvious type.
---@param t java-tools.java.Token
---@return string|nil
local function literal_type(t)
  if t.t == 'string' then
    return 'String'
  elseif t.t == 'char' then
    return 'char'
  elseif t.t == 'ident' and (t.v == 'true' or t.v == 'false') then
    return 'boolean'
  elseif t.t ~= 'number' then
    return nil
  elseif t.v:find('^[%d_]+$') then
    return 'int'
  elseif t.v:find('^[%d_]+[lL]$') then
    return 'long'
  elseif t.v:find('^[%d_]*%.?[%d_]+[fF]$') then
    return 'float'
  elseif t.v:find('^[%d_]*%.[%d_]+$') or t.v:find('^[%d_]+%.?[dD]$') then
    return 'double'
  end
end

---Whether tokens `a` to `b` are a name, a call chain or a literal, which a cast covers.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@return boolean
local function simple_operand(f, a, b)
  local k = a

  while k <= b do
    local t = f.toks[k]

    if t.t == 'op' and (t.v == '(' or t.v == '[') and f:pair(k) then
      k = f:pair(k)
    elseif not (t.t == 'ident' or t.t == 'string' or t.t == 'number' or t.t == 'char' or t.v == '.') then
      return false
    end

    k = k + 1
  end

  return a <= b
end

---Whether the initializer of tokens `a` to `b` states the type tokens `ts` to `te`.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@param ts integer
---@param te integer
---@return boolean
local function obvious(f, a, b, ts, te)
  local want = code.key(f, ts, te)

  if a == b then
    return literal_type(f.toks[a]) == want
  elseif f:is(a, 'new') then
    local ne = code.type_end(f, a + 1)

    return ne ~= nil and code.key(f, a + 1, ne) == want and f:is(ne + 1, '(') and f:pair(ne + 1) == b
  elseif f:is(a, '(') then
    local close = f:pair(a)

    return close ~= nil
      and close < b
      and code.key(f, a + 1, close - 1) == want
      and code.plain_type(f, ts, te)
      and simple_operand(f, close + 1, b)
  end

  return false
end

---Whether token `i` starts a statement.
---@param f java-tools.concurrency.File
---@param i integer
---@return boolean
local function statement_start(f, i)
  local before = f.toks[i - 1]

  return before ~= nil
    and before.t == 'op'
    and (before.v == ';' or before.v == '{' or before.v == '}' or before.v == '(' and f:is(i - 2, 'for'))
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not f.var or not facts.supported('var', f.major, f.preview) then
    return out
  end

  for i, t in ipairs(f.toks) do
    if t.t == 'ident' and statement_start(f, i) then
      local ts = f:is(i, 'final') and i + 1 or i
      local te = code.type_end(f, ts)
      local name = te and f:name(te + 1)
      local stop = name and f:is(te + 2, '=') and code.stmt_last(f, te + 3)

      if
        stop
        and f.toks[ts].v ~= 'var'
        and f:is(stop, ';')
        and obvious(f, te + 3, stop - 1, ts, te)
        and f:method_of(i)
      then
        out[#out + 1] = code.hint(f, ts, te, 'var', 'The type is clear from the right side, var is enough', {
          title = 'Use var',
          edits = { f:replace(ts, te, 'var') },
          bulk = false,
        })
      end
    end
  end

  return out
end

return M
