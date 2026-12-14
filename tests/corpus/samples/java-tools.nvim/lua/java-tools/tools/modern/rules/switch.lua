---@mod java-tools.tools.modern.rules.switch switch statements as switch expressions
---
---@brief [[
---A `switch` statement whose every case assigns the same variable, or whose every case
---returns, becomes a switch expression with arrow labels (Java 14, JEP 361):
---
---  `case A: case B: v = 1; break; default: v = 2;`  ->  `v = switch (x) { case A, B -> 1; default -> 2; };`
---
---A case may throw instead. The switch needs a `default`, because an expression has to
---cover every value, and a group may not mix labels with `default`, which only works
---with `case null, default` in Java 21. Anything else in a case body leaves the switch
---as it is, and so does a comment inside it, which the rewrite would drop.
---@brief ]]

local code = require('java-tools.tools.modern.code')
local facts = require('java-tools.tools.modern.facts')

local M = {}

-- Tokens a constant case label may be made of, besides names, numbers and literals.
local LABEL_OPS = { [','] = true, ['.'] = true, ['-'] = true, ['+'] = true }

---Text of the old-style label from token `a` to `b`, nil when it is not a plain constant.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@return string[]|nil
local function labels(f, a, b)
  local out, from = {}, a

  for k = a, b + 1 do
    local t = f.toks[k]

    if k == b + 1 or t.v == ',' and t.t == 'op' then
      if k == from or f.toks[k - 1].v == 'null' then
        return nil
      end

      out[#out + 1] = f:slice(from, k - 1)
      from = k + 1
    elseif t.t == 'op' and not LABEL_OPS[t.v] or t.t == 'ident' and (t.v == 'when' or f:name(k + 1)) then
      return nil
    end
  end

  return out
end

---One arm of an old-style switch: its labels and what its statements do.
---@class java-tools.modern.Arm
---@field labels string[]
---@field kind 'assign'|'return'|'throw'
---@field name? string Variable of an assignment.
---@field body string Text after `=`, `return` or the throw itself.

---Reads the statements of one group of cases. `last` tells the final group, which may
---omit its `break`.
---@param f java-tools.concurrency.File
---@param stmts { [1]: integer, [2]: integer }[]
---@param last boolean
---@return { kind: string, name?: string, body: string }|nil
local function arm_of(f, stmts, last)
  local first = stmts[1]
  local a, b = first[1], first[2]
  local v = f.toks[a].v

  if v == 'throw' then
    return #stmts == 1 and { kind = 'throw', body = f:slice(a, b - 1) } or nil
  end

  if v == 'return' then
    return #stmts == 1 and b > a + 1 and { kind = 'return', body = f:slice(a + 1, b - 1) } or nil
  end

  local name = f:name(a)

  if not name or not f:is(a + 1, '=') or b <= a + 2 then
    return nil
  end

  local second = stmts[2]
  local broke = second and #stmts == 2 and second[2] == second[1] + 1 and f:is(second[1], 'break')

  if #stmts == 1 and last or broke then
    return { kind = 'assign', name = name, body = f:slice(a + 2, b - 1) }
  end
end

---The arms of the switch whose body opens at token `open`, with the labels of empty
---groups merged into the next one. Nil when something does not fit.
---@param f java-tools.concurrency.File
---@param open integer
---@return java-tools.modern.Arm[]|nil
local function arms_of(f, open)
  local close = f:pair(open)
  local arms, pending, k = {}, {}, open + 1

  while k < close do
    local default = f:is(k, 'default') and f:is(k + 1, ':')
    local colon = default and k + 1 or k

    if not default then
      while colon < close and not f:is(colon, ':') and not f:is(colon, '->') do
        colon = colon + 1
      end

      if not f:is(k, 'case') or not f:is(colon, ':') then
        return nil
      end
    end

    local found = default and { 'default' } or labels(f, k + 1, colon - 1)

    if not found or default and #pending > 0 then
      return nil
    end

    vim.list_extend(pending, found)
    k = colon + 1

    local stmts = {}

    while k < close and not f:is(k, 'case') and not f:is(k, 'default') do
      local last = code.stmt_last(f, k)

      if not last or last > close then
        return nil
      end

      stmts[#stmts + 1] = { k, last }
      k = last + 1
    end

    if #stmts > 0 then
      local arm = arm_of(f, stmts, k == close)

      if not arm or default and #pending > 1 then
        return nil
      end

      arm.labels, pending = pending, {}
      arms[#arms + 1] = arm
    end
  end

  return #pending == 0 and arms or nil
end

---Whether the arms are all assignments of one variable or all returns, with a default
---and at least one value.
---@param arms java-tools.modern.Arm[]
---@return string|nil kind, string|nil name
local function shape(arms)
  local kind, name, default = nil, nil, false

  for _, arm in ipairs(arms) do
    default = default or arm.labels[1] == 'default'

    if arm.kind ~= 'throw' then
      if kind and (kind ~= arm.kind or name ~= arm.name) then
        return nil
      end

      kind, name = arm.kind, arm.name
    end
  end

  return default and kind or nil, name
end

---The text of the switch expression.
---@param f java-tools.concurrency.File
---@param i integer
---@param arms java-tools.modern.Arm[]
---@param head string
---@return string
local function render(f, i, arms, head)
  local sel_close = f:pair(i + 1)
  local base = code.indent(f, f.toks[i].s)
  local open = sel_close + 1
  local case_indent = code.indent(f, f.toks[open + 1].s)
  local unit = #case_indent > #base and case_indent:sub(#base + 1) or code.unit(base)
  local out = { head .. 'switch ' .. f:slice(i + 1, sel_close) .. ' {' }

  for _, arm in ipairs(arms) do
    local label = arm.labels[1] == 'default' and 'default' or 'case ' .. table.concat(arm.labels, ', ')
    out[#out + 1] = ('%s%s%s -> %s;'):format(base, unit, label, arm.body)
  end

  out[#out + 1] = base .. '};'

  return table.concat(out, '\n')
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not facts.supported('switch_expression', f.major, f.preview) then
    return out
  end

  for i, t in ipairs(f.toks) do
    local before = f.toks[i - 1]
    local statement = before and (before.v == ';' or before.v == '{' or before.v == '}') and before.t == 'op'

    if
      t.t == 'ident'
      and t.v == 'switch'
      and statement
      and f:is(i + 1, '(')
      and f:pair(i + 1)
      and f:is(f:pair(i + 1) + 1, '{')
    then
      local open = f:pair(i + 1) + 1
      local close = f:pair(open)
      local arms = code.clean(f, i, close) and arms_of(f, open)
      local kind, name = shape(arms or {})

      if kind then
        local head = kind == 'return' and 'return ' or name .. ' = '

        out[#out + 1] = code.hint(f, i, f:pair(i + 1), 'switch-expression', 'This switch can be a switch expression', {
          title = 'Convert to a switch expression',
          edits = { f:replace(i, close, render(f, i, arms, head)) },
        })
      end
    end
  end

  return out
end

return M
