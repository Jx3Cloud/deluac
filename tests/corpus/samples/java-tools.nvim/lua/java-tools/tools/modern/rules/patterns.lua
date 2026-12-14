---@mod java-tools.tools.modern.rules.patterns pattern matching in switch and record patterns
---
---@brief [[
---Two rewrites that need Java 21 (JEP 441 and JEP 440):
---
---  An `if / else if` chain of `x instanceof A a` tests on one variable becomes
---  `switch (x) { case A a -> {...} case B b -> {...} case null, default -> {...} }`.
---  `case null, default` keeps what the chain did with null: the else branch runs.
---  Every tested type must be one nothing can extend, so no case can dominate another and
---  none is the type of the variable. A branch that uses `break` stays as it is, because
---  inside a switch it would leave the switch instead of the loop around it.
---
---  `if (o instanceof Point p) { int x = p.x(); int y = p.y(); ... }` becomes
---  `if (o instanceof Point(int x, int y))` when the block starts by reading every
---  component of a record and never uses `p` again.
---@brief ]]

local code = require('java-tools.tools.modern.code')
local facts = require('java-tools.tools.modern.facts')
local instanceof = require('java-tools.tools.modern.rules.instanceof')
local types = require('java-tools.tools.modern.types')

local M = {}

---Whether any token from `a` to `b` is the word `word`.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@param word string
---@return boolean
local function mentions(f, a, b, word)
  for k = a, b do
    if f:is(k, word) then
      return true
    end
  end

  return false
end

---The branch `if (x instanceof T name) {` at token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@return { var: integer, ts: integer, te: integer, name: string, open: integer, close: integer }|nil
local function branch(f, k)
  local close = f:is(k + 1, '(') and f:pair(k + 1)
  local te = close and instanceof.test_at(f, k + 2)
  local name = te and f:name(te + 1)

  if name and close == te + 2 and f:is(close + 1, '{') and f:pair(close + 1) then
    return { var = k + 2, ts = k + 4, te = te, name = name, open = close + 1, close = f:pair(close + 1) }
  end
end

---The branches of the chain that starts at the `if` at token `i`, the else block and
---the last token. Nil when the chain is not made of tests on one variable.
---@param f java-tools.concurrency.File
---@param i integer
---@return table[]|nil, table|nil, integer|nil
local function chain(f, i)
  local arms, k = {}, i

  while true do
    local arm = branch(f, k)

    if not arm or #arms > 0 and f.toks[arm.var].v ~= f.toks[arms[1].var].v then
      return nil
    end

    arms[#arms + 1] = arm

    if not f:is(arm.close + 1, 'else') then
      return arms, nil, arm.close
    elseif f:is(arm.close + 2, 'if') then
      k = arm.close + 2
    elseif f:is(arm.close + 2, '{') and f:pair(arm.close + 2) then
      return arms, { open = arm.close + 2, close = f:pair(arm.close + 2) }, f:pair(arm.close + 2)
    else
      return nil
    end
  end
end

---Whether the chain can be a switch without changing what it does or failing to compile.
---@param f java-tools.concurrency.File
---@param arms table[]
---@param tail table|nil
---@return boolean
local function convertible(f, arms, tail)
  local seen = {}
  local var = f.toks[arms[1].var].v
  local declared = f:type_before(var, arms[1].var)

  for _, arm in ipairs(arms) do
    local name = f.toks[arm.te].v
    local key = code.key(f, arm.ts, arm.te)

    if
      seen[key]
      or name == 'Object'
      or name == declared
      or not types.leaf(f, name)
      or mentions(f, arm.open, arm.close, 'break')
      or mentions(f, arm.open, arm.close, 'yield')
    then
      return false
    end

    seen[key] = true
  end

  return not tail or not (mentions(f, tail.open, tail.close, 'break') or mentions(f, tail.open, tail.close, 'yield'))
end

---The text of the switch for a chain.
---@param f java-tools.concurrency.File
---@param i integer
---@param arms table[]
---@param tail table|nil
---@return string
local function render(f, i, arms, tail)
  local base = code.indent(f, f.toks[i].s)
  local unit = code.unit(base)
  local out = { ('switch (%s) {'):format(f.toks[arms[1].var].v) }

  local function block(open, close)
    return code.reindent(f:slice(open, close), unit)
  end

  for _, arm in ipairs(arms) do
    local pattern = f:slice(arm.ts, arm.te) .. ' ' .. arm.name
    out[#out + 1] = ('%s%scase %s -> %s'):format(base, unit, pattern, block(arm.open, arm.close))
  end

  out[#out + 1] = ('%s%scase null, default -> %s'):format(base, unit, tail and block(tail.open, tail.close) or '{}')
  out[#out + 1] = base .. '}'

  return table.concat(out, '\n')
end

---@param f java-tools.concurrency.File
---@param i integer
---@return table|nil
local function pattern_switch(f, i)
  if f:is(i - 1, 'else') then
    return nil
  end

  local arms, tail, last = chain(f, i)

  if not arms or #arms < 2 or not code.clean(f, i, last) or not convertible(f, arms, tail) then
    return nil
  end

  return code.hint(f, i, i, 'pattern-switch', 'This instanceof chain can be a switch over patterns', {
    title = 'Convert to a switch with patterns',
    edits = { f:replace(i, last, render(f, i, arms, tail)) },
  })
end

---The declaration `[final] Type name = p.component();` in tokens `a` to `b`, as the
---component it reads and the text of the pattern part.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@param pname string Name of the pattern variable.
---@param components { name: string, type: string }[]
---@return integer|nil index, string|nil text
local function component_read(f, a, b, pname, components)
  local at = f:is(a, 'final') and a + 1 or a
  local ae = code.type_end(f, at)

  if
    not ae
    or not f:name(ae + 1)
    or not f:is(ae + 2, '=')
    or not f:is(ae + 3, pname)
    or not f:is(ae + 4, '.')
    or not f:is(ae + 6, '(')
    or not f:is(ae + 7, ')')
    or ae + 8 ~= b
  then
    return nil
  end

  local read = f:name(ae + 5)

  for index, component in ipairs(components) do
    local declared = types.squash(f:slice(at, ae))

    if component.name == read and (declared == 'var' or declared == types.squash(component.type)) then
      return index, f:slice(a, ae + 1)
    end
  end
end

---@param f java-tools.concurrency.File
---@param i integer
---@return table|nil
local function record_pattern(f, i)
  local arm = branch(f, i)
  local ty = arm and types.find(f, f.toks[arm.te].v)
  local stmts = ty and ty.kind == 'record' and #ty.components > 0 and code.statements(f, arm.open)
  local n = ty and #ty.components

  if not stmts or #stmts < n then
    return nil
  end

  local parts = {}

  for k = 1, n do
    local index, text = component_read(f, stmts[k][1], stmts[k][2], arm.name, ty.components)

    if not index or parts[index] then
      return nil
    end

    parts[index] = text
  end

  if mentions(f, stmts[n][2] + 1, arm.close, arm.name) or not code.clean(f, stmts[1][1], stmts[n][2]) then
    return nil
  end

  local pattern = ('%s(%s)'):format(f:slice(arm.ts, arm.te), table.concat(parts, ', '))

  return code.hint(f, arm.var, arm.te + 1, 'record-pattern', 'A record pattern can read the components here', {
    title = 'Use a record pattern',
    edits = { f:replace(arm.ts, arm.te + 1, pattern), code.delete(f, stmts[1][1], stmts[n][2]) },
  })
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}
  local switches = facts.supported('switch_patterns', f.major, f.preview)
  local records = facts.supported('record_patterns', f.major, f.preview)

  for i, t in ipairs(f.toks) do
    if t.t == 'ident' and t.v == 'if' then
      local found = switches and pattern_switch(f, i) or records and record_pattern(f, i)
      out[#out + 1] = found or nil
    end
  end

  return out
end

return M
