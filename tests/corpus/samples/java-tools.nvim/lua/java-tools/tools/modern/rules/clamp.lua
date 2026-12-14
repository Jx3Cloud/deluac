---@mod java-tools.tools.modern.rules.clamp keep a number between two bounds
---
---@brief [[
---`Math.clamp` (Java 21) does what a `max` around a `min` does:
---
---  `Math.max(lo, Math.min(hi, v))` and `Math.min(hi, Math.max(lo, v))` become
---  `Math.clamp(v, lo, hi)`.
---
---The bounds must be number literals or `static final` constants, `lo` no bigger than `hi`
---when both values are visible. `v` is a name or a short arithmetic expression, with no
---calls. The bounds and everything in `v` must be declared `int`, `long`, `float` or
---`double`, all the same, because `Math.clamp` picks its overload by type and a mix could
---change the result type. `clamp` throws `IllegalArgumentException` when `lo` is bigger
---than `hi`, so a fix whose bounds are not both literals is left out of "Modernize this
---file".
---@brief ]]

local code = require('java-tools.tools.modern.code')
local facts = require('java-tools.tools.modern.facts')

local M = {}

local PRIMITIVES = { int = true, long = true, float = true, double = true }

local ARITHMETIC = { ['+'] = true, ['-'] = true, ['*'] = true, ['/'] = true, ['%'] = true }

---The primitive type of a number literal token, and its value when it is plain decimal.
---@param tok java-tools.java.Token
---@return string type, number|nil value
local function literal(tok)
  local text = tok.v:gsub('_', '')
  local hex = text:match('^0[xX]') ~= nil
  local suffix = text:sub(-1):lower()
  local decimal = not hex and (suffix == 'l' or text:match('^[1-9]%d*$') or text == '0')
  local value = decimal and tonumber((text:gsub('[lL]$', ''))) or nil

  if suffix == 'l' then
    return 'long', value
  elseif not hex and (suffix == 'f') then
    return 'float', nil
  elseif not hex and (text:find('[.eEdD]') or suffix == 'd') then
    return 'double', nil
  end

  return 'int', value
end

---The primitive type the name at token `at` was declared with.
---@param f java-tools.concurrency.File
---@param name string
---@param at integer
---@return string|nil
local function primitive(f, name, at)
  local ty = f:declaration(name, at, function(text)
    return PRIMITIVES[text] == true
  end)

  return ty and f:name(ty) or nil
end

---The `static final` constant `name`, as its type and its value when it is a plain literal.
---@param f java-tools.concurrency.File
---@param name string
---@return string|nil type, number|nil value
local function constant(f, name)
  for _, j in ipairs(f:positions(name)) do
    local ty = f:name(j - 1)

    if ty and PRIMITIVES[ty] and f:is(j - 2, 'final') and f:is(j - 3, 'static') and f:is(j + 1, '=') then
      local sign = f:is(j + 2, '-') and 1 or 0
      local tok = f.toks[j + 2 + sign]
      local value = tok and tok.t == 'number' and f:is(j + 3 + sign, ';') and select(2, literal(tok))

      return ty, value and (sign == 1 and -value or value) or nil
    end
  end
end

---Type and value of tokens `a` to `b` when they are a bound: a number literal, maybe
---negative, or a constant.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@return string|nil type, number|nil value
local function bound(f, a, b)
  local sign = f:is(a, '-') and 1 or 0
  local tok = f.toks[a + sign]

  if b ~= a + sign or not tok then
    return nil
  end

  if tok.t == 'number' then
    local ty, value = literal(tok)

    return ty, value and (sign == 1 and -value or value) or nil
  elseif tok.t == 'ident' and sign == 0 and not f:is(a - 1, '.') then
    return constant(f, tok.v)
  end
end

---The primitive type of the expression in tokens `a` to `b`, when it is names and number
---literals joined by arithmetic and all of one type.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@return string|nil
local function expression(f, a, b)
  local found

  for i = a, b do
    local tok, ty = f.toks[i], nil

    if tok.t == 'number' then
      ty = literal(tok)
    elseif tok.t == 'ident' and not f:is(i - 1, '.') and not f:is(i + 1, '.') and not f:is(i + 1, '(') then
      ty = primitive(f, tok.v, a)
    elseif not (tok.t == 'op' and ARITHMETIC[tok.v]) then
      return nil
    end

    if tok.t ~= 'op' and (not ty or found and found ~= ty) then
      return nil
    end

    found = ty or found
  end

  return found
end

---The arguments of the `Math.<call>(...)` that starts at token `k`, when it is one.
---@param f java-tools.concurrency.File
---@param k integer
---@param call string
---@return { [1]: integer, [2]: integer }[]|nil args, integer|nil close
local function math_call(f, k, call)
  if f:seq(k, 'Math', '.', call, '(') and not f:is(k - 1, '.') then
    local close = f:pair(k + 3)
    local args = close and f:args(k + 3) or {}

    return #args == 2 and args or nil, close
  end
end

---The index of the argument that is the bound, when exactly one of the two is.
---@param f java-tools.concurrency.File
---@param args { [1]: integer, [2]: integer }[]
---@return integer|nil
local function bound_at(f, args)
  local first = bound(f, args[1][1], args[1][2]) ~= nil
  local second = bound(f, args[2][1], args[2][2]) ~= nil

  return first ~= second and (first and 1 or 2) or nil
end

---`Math.max(lo, Math.min(hi, v))` and its mirror, at the `Math` token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@return table|nil
local function clamp(f, k)
  local outer = f:is(k + 2, 'max') and 'max' or 'min'
  local args, close = math_call(f, k, outer)
  local at = args and bound_at(f, args)
  local inside = at and math_call(f, args[3 - at][1], outer == 'max' and 'min' or 'max')

  if not (inside and f:pair(args[3 - at][1] + 3) == args[3 - at][2]) then
    return nil
  end

  local inner = bound_at(f, inside)

  if not inner then
    return nil
  end

  local v = inside[3 - inner]
  local lo, hi = args[at], inside[inner]

  if outer == 'min' then
    lo, hi = hi, lo
  end

  local lo_type, lo_value = bound(f, lo[1], lo[2])
  local hi_type, hi_value = bound(f, hi[1], hi[2])
  local known = lo_value ~= nil and hi_value ~= nil

  if not (lo_type == hi_type and expression(f, v[1], v[2]) == lo_type) or known and lo_value > hi_value then
    return nil
  end

  local text = ('Math.clamp(%s, %s, %s)'):format(f:slice(v[1], v[2]), f:slice(lo[1], lo[2]), f:slice(hi[1], hi[2]))
  local fix = { title = 'Use Math.clamp()', edits = { f:replace(k, close, text) }, bulk = known }
  local message = 'Math.clamp() says this directly. It throws if the low bound is above the high one.'

  return code.hint(f, k, close, 'math-clamp', message, fix)
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not facts.supported('math_clamp', f.major, f.preview) then
    return out
  end

  for _, k in ipairs(f:positions('Math')) do
    if f:is(k + 2, 'max') or f:is(k + 2, 'min') then
      out[#out + 1] = clamp(f, k) or nil
    end
  end

  return out
end

return M
