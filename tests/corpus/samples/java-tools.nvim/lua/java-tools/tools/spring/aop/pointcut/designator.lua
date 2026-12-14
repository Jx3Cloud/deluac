---@mod java-tools.tools.spring.aop.pointcut.designator the arguments of a designator
---
---@brief [[
---Reads what goes between the parentheses of a designator: the method pattern of
---`execution`, parameter lists, type patterns and bean names. A mistake raises one
---error with its span, which the parser turns into its result.
---@brief ]]

local pattern = require('java-tools.tools.spring.aop.pointcut.pattern')

local M = {}

local MODIFIERS = {
  public = true,
  protected = true,
  private = true,
  static = true,
  final = true,
  abstract = true,
  synchronized = true,
  native = true,
  strictfp = true,
}

---@param s integer
---@param e integer
---@param message string
local function fail(s, e, message)
  error({ s = s, e = e, message = message }, 0)
end

---@param t java-tools.aop.Token
---@param message? string
local function unexpected(t, message)
  fail(t.s, t.e, message or ("Unexpected '%s'"):format(t.v))
end

---@param t java-tools.aop.Token
---@param negated? boolean
---@return java-tools.aop.TypePattern
local function type_of(t, negated)
  if t.k ~= 'word' then
    unexpected(t)
  end

  local problem = pattern.problem(t.v)

  if problem then
    fail(t.s, t.e, problem)
  end

  local p = pattern.compile(t.v, negated)
  p.s, p.e = t.s, t.e

  return p
end

---The tokens between the parenthesis at `i` and its match.
---@param toks java-tools.aop.Token[]
---@param i integer Index of the `(`.
---@return java-tools.aop.Token[] inside, integer close Index of the `)`.
local function group(toks, i)
  local depth = 0

  for j = i, #toks do
    if toks[j].k == '(' then
      depth = depth + 1
    elseif toks[j].k == ')' then
      depth = depth - 1

      if depth == 0 then
        return vim.list_slice(toks, i + 1, j - 1), j
      end
    end
  end

  fail(toks[i].s, toks[i].e, "This '(' is never closed")
end

---Items between commas, each an optional `!` and a word.
---@param r java-tools.aop.Token[]
---@param from integer
---@param to integer
---@return java-tools.aop.Param[]
local function params(r, from, to)
  local out = {}
  local i = from

  while i <= to do
    local negated = r[i].k == '!'
    local at = negated and i + 1 or i
    local t = r[at]

    if at > to or t.k == ',' then
      fail(r[i].s, r[i].e, 'A parameter pattern is missing')
    end

    out[#out + 1] = t.v == '..' and { dots = true } or { pattern = type_of(t, negated) }
    i = at + 1

    if i <= to then
      if r[i].k ~= ',' then
        unexpected(r[i])
      end

      if i == to then
        fail(r[i].s, r[i].e, 'A parameter pattern is missing after the comma')
      end

      i = i + 1
    end
  end

  return out
end

---Splits `com.shop..*Service.find*` into the declaring type and the method name.
---@param word string
---@return string|nil declaring, string name
local function split(word)
  for i = #word, 1, -1 do
    if word:sub(i, i) == '.' and word:sub(i - 1, i - 1) ~= '.' and word:sub(i + 1, i + 1) ~= '.' then
      return word:sub(1, i - 1), word:sub(i + 1)
    end
  end

  local last = 0

  for at in word:gmatch('()%.%.') do
    last = at
  end

  if last > 0 then
    return word:sub(1, last - 1) .. '..*', word:sub(last + 2)
  end

  return nil, word
end

---@param node java-tools.aop.Node
---@param r java-tools.aop.Token[]
---@param open java-tools.aop.Token
---@param close java-tools.aop.Token
function M.execution(node, r, open, close)
  if #r == 0 then
    fail(open.s, close.e, 'execution needs a method pattern, like * *(..)')
  end

  local lp
  for i, t in ipairs(r) do
    if t.k == '(' then
      lp = i
      break
    end
  end

  if not lp then
    unexpected(r[#r], 'The method pattern needs a parameter list, like (..)')
  end

  local i = 1
  node.mods = {}

  while r[i] and i < lp do
    local negated = r[i].k == '!'
    local t = r[negated and i + 1 or i]

    if t and t.k == 'word' and MODIFIERS[t.v] then
      node.mods[#node.mods + 1] = { name = t.v, negated = negated }
      i = negated and i + 2 or i + 1
    else
      break
    end
  end

  local negated = r[i] and r[i].k == '!'
  local ret = r[negated and i + 1 or i]
  local at = negated and i + 2 or i + 1
  local name = r[at]

  if not ret or ret.k == '(' then
    fail(r[lp].s, r[lp].e, 'The method pattern needs a return type, like * name(..)')
  elseif not name or name.k == '(' then
    fail(ret.s, ret.e, 'The method pattern needs a return type before the name, like * ' .. ret.v .. '(..)')
  elseif name.k ~= 'word' then
    unexpected(name)
  elseif at + 1 ~= lp then
    unexpected(r[at + 1])
  end

  node.ret = type_of(ret, negated)

  local declaring, method = split(name.v)

  if method == '' then
    fail(name.s, name.e, 'The method name is missing after the last dot')
  end

  if declaring then
    local d = type_of { k = 'word', v = declaring, s = name.s, e = name.s + #declaring - 1 }
    node.decl = d
  end

  node.method = pattern.compile(method)
  node.method.s = name.e - #method + 1
  node.method.e = name.e

  local _, rp = group(r, lp)
  node.params = params(r, lp + 1, rp - 1)
  node.throws = {}

  if r[rp + 1] then
    if not (r[rp + 1].k == 'word' and r[rp + 1].v == 'throws') then
      unexpected(r[rp + 1])
    end

    local last = r[rp + 1]
    local j = rp + 2

    while r[j] do
      local neg = r[j].k == '!'
      local t = r[neg and j + 1 or j]

      if not t then
        fail(last.s, last.e, 'A type is missing after throws')
      end

      node.throws[#node.throws + 1] = type_of(t, neg)
      last = t
      j = neg and j + 2 or j + 1

      if r[j] then
        if r[j].k ~= ',' then
          unexpected(r[j])
        end

        j = j + 1
      end
    end

    if #node.throws == 0 then
      fail(last.s, last.e, 'A type is missing after throws')
    end
  end
end

---Joins nodes for a designator that takes a type pattern: `within(A || B)` is
---`within(A) || within(B)`, and `within(!A)` is `not within(A)`.
---@param node java-tools.aop.Node
---@param r java-tools.aop.Token[]
---@param open java-tools.aop.Token
---@param close java-tools.aop.Token
---@return java-tools.aop.Node
function M.typed(node, r, open, close)
  if #r == 0 then
    fail(open.s, close.e, ('%s needs a type'):format(node.name))
  end

  local function single(list)
    local negated = list[1].k == '!'
    local t = list[negated and 2 or 1]

    -- An annotated type pattern, like within(@Service *): the types with that annotation.
    local annotation

    if t and t.k == 'word' and t.v:sub(1, 1) == '@' and list[(negated and 3 or 2)] then
      annotation = type_of { k = 'word', v = t.v:sub(2), s = t.s + 1, e = t.e }
      t = list[negated and 3 or 2]
    end

    local width = (negated and 2 or 1) + (annotation and 1 or 0)

    if not t or #list > width then
      unexpected(list[width + 1] or list[1])
    end

    local arg = type_of(t)
    arg.annotation = annotation

    local one = {
      k = 'des',
      name = node.name,
      s = list[negated and 2 or 1].s,
      e = t.e,
      name_s = node.name_s,
      name_e = node.name_e,
      arg = arg,
    }

    return negated and { k = 'not', s = list[1].s, e = t.e, x = one } or one
  end

  local function chain(list, op)
    local parts, cur = {}, {}

    for _, t in ipairs(list) do
      if t.k == op then
        parts[#parts + 1] = cur
        cur = {}
      else
        cur[#cur + 1] = t
      end
    end

    parts[#parts + 1] = cur

    local out

    for _, part in ipairs(parts) do
      if #part == 0 then
        fail(open.s, close.e, 'A type is missing next to ' .. op)
      end

      local n = op == '||' and chain(part, '&&') or single(part)
      out = out and { k = op == '||' and 'or' or 'and', s = out.s, e = n.e, l = out, r = n } or n
    end

    return out
  end

  local out = chain(r, '||')
  out.s, out.e = node.s, node.e

  return out
end

---@param node java-tools.aop.Node
---@param text string
---@param open java-tools.aop.Token
---@param close java-tools.aop.Token
function M.bean(node, text, open, close)
  local name = vim.trim(text:sub(open.e + 1, close.s - 1))

  if name == '' then
    fail(open.s, close.e, 'bean needs a bean name, like bean(*Service)')
  elseif name:find('[%s(),!]') then
    fail(open.e + 1, close.s - 1, 'bean takes one bean name, and || joins separate bean(...) designators')
  end

  node.bean = name
end

M.fail = fail
M.unexpected = unexpected
M.group = group
M.params = params

return M
