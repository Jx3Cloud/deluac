---@mod java-tools.tools.modern.rules.instanceof pattern matching for instanceof
---
---@brief [[
---Three shapes become `x instanceof Foo f` (Java 16, JEP 394):
---
---  `if (x instanceof Foo) { Foo f = (Foo) x; ... }`
---  `if (!(x instanceof Foo)) return ...; Foo f = (Foo) x;`, and the same with throw,
---  continue or break, where `f` stays in scope for the rest of the block as before
---  `x instanceof Foo && ((Foo) x).y`, in a return or an if condition made only of `&&`,
---  where each cast of `x` after the test becomes `f`. This is the shape of `equals`.
---
---Only plain types are rewritten: with type arguments the cast is unchecked and the
---pattern would not compile. The cast must be the first statement, so no code runs
---between the test and the cast.
---@brief ]]

local code = require('java-tools.tools.modern.code')
local facts = require('java-tools.tools.modern.facts')

local M = {}

local TITLE = 'Use a pattern variable instead of the cast'
local MESSAGE = 'Pattern matching for instanceof replaces the cast'

-- Words a pattern variable cannot be called, whatever the type is.
local RESERVED = { class = true, enum = true, interface = true, default = true, package = true, int = true }

---Index of the last token of `x instanceof Type` when it starts at token `v`.
---@param f java-tools.concurrency.File
---@param v integer
---@return integer|nil
local function test_at(f, v)
  if not f:name(v) or not f:is(v + 1, 'instanceof') then
    return nil
  end

  local te = code.type_end(f, v + 2)

  return te and code.plain_type(f, v + 2, te) and te or nil
end

M.test_at = test_at

---Whether the variable already has the tested type, where a pattern is an error before 21.
---@param f java-tools.concurrency.File
---@param v integer
---@param te integer
---@return boolean
local function redundant(f, v, te)
  return f:type_before(f.toks[v].v, v) == f.toks[te].v
end

---The declaration `[final] Type name = (Type) x;` that starts at token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@param v integer Token of the variable.
---@param ts integer First token of the tested type.
---@param te integer
---@return { last: integer, name: string, final: boolean }|nil
local function cast_decl(f, k, v, ts, te)
  local final = f:is(k, 'final')
  local a = final and k + 1 or k
  local ae = code.type_end(f, a)
  local want = code.key(f, ts, te)

  if not ae or code.key(f, a, ae) ~= want then
    return nil
  end

  local name = f:name(ae + 1)
  local ce = ae + 3 + (te - ts + 1)

  if
    name
    and f:is(ae + 2, '=')
    and f:is(ae + 3, '(')
    and code.key(f, ae + 4, ce) == want
    and f:is(ce + 1, ')')
    and f:is(ce + 2, f.toks[v].v)
    and f:is(ce + 3, ';')
  then
    return { last = ce + 3, name = name, final = final }
  end
end

---Edits that put `name` on the test whose type is tokens `ts` to `te`.
---@param f java-tools.concurrency.File
---@param ts integer
---@param te integer
---@param decl { name: string, final: boolean }
---@return table[]
local function bind(f, ts, te, decl)
  local edits = { { s = f.toks[te].e + 1, e = f.toks[te].e + 1, text = ' ' .. decl.name } }

  if decl.final then
    table.insert(edits, 1, { s = f.toks[ts].s, e = f.toks[ts].s, text = 'final ' })
  end

  return edits
end

---`if (x instanceof Foo) { Foo f = (Foo) x; ...`
---@param f java-tools.concurrency.File
---@param i integer
---@return table|nil
local function positive(f, i)
  local v = i + 2
  local te = test_at(f, v)

  if not te or not f:is(te + 1, ')') or not f:is(te + 2, '{') or redundant(f, v, te) then
    return nil
  end

  local decl = cast_decl(f, te + 3, v, v + 2, te)

  if not decl then
    return nil
  end

  local edits = bind(f, v + 2, te, decl)
  edits[#edits + 1] = code.delete(f, te + 3, decl.last)

  return code.hint(f, v, te, 'instanceof', MESSAGE, { title = TITLE, edits = edits })
end

---`if (!(x instanceof Foo)) return; Foo f = (Foo) x;`
---@param f java-tools.concurrency.File
---@param i integer
---@return table|nil
local function negated(f, i)
  local v = i + 4
  local te = f:is(i + 2, '!') and f:is(i + 3, '(') and test_at(f, v)

  if not te or not f:is(te + 1, ')') or not f:is(te + 2, ')') or redundant(f, v, te) then
    return nil
  end

  local last = code.stmt_last(f, te + 3)

  if not last or f:is(last + 1, 'else') then
    return nil
  end

  local first = te + 3

  if f:is(first, '{') then
    local stmts = code.statements(f, first)
    first = stmts and stmts[#stmts] and stmts[#stmts][1] or nil
  end

  local decl = first and code.leaves(f, first) and cast_decl(f, last + 1, v, v + 2, te)

  if not decl then
    return nil
  end

  local edits = bind(f, v + 2, te, decl)
  edits[#edits + 1] = code.delete(f, last + 1, decl.last)

  return code.hint(f, v, te, 'instanceof', MESSAGE, { title = TITLE, edits = edits })
end

---A name for the pattern variable that nothing in the file uses.
---@param f java-tools.concurrency.File
---@param type_name string
---@return string|nil
local function fresh_name(f, type_name)
  local names = f:names()
  local own = type_name:sub(1, 1):lower() .. type_name:sub(2)

  for _, name in ipairs { 'other', 'that', own } do
    if not names[name] and not RESERVED[name] then
      return name
    end
  end
end

---Whether the tokens `from` to `to` hold `||`, `?` or a lambda arrow outside any group.
---@param f java-tools.concurrency.File
---@param from integer
---@param to integer
---@return boolean
local function branches(f, from, to)
  local k = from

  while k <= to do
    if f:is(k, '(') or f:is(k, '[') or f:is(k, '{') then
      k = f:pair(k) or to
    elseif f:is(k, '||') or f:is(k, '?') or f:is(k, '->') then
      return true
    end

    k = k + 1
  end

  return false
end

---Edit that replaces the cast whose `(` is token `k` and whose variable is token `v`.
---@param f java-tools.concurrency.File
---@param k integer
---@param v integer
---@param name string
---@return table
local function uncast(f, k, v, name)
  local before = f.toks[k - 2]
  local call = before and (before.t == 'ident' and not code.KEYWORDS[before.v] or before.v == ')' or before.v == ']')

  if f:is(k - 1, '(') and f:pair(k - 1) == v + 1 and not call and f:is(v + 2, '.') then
    return f:replace(k - 1, v + 1, name)
  end

  return f:replace(k, v, name)
end

---`x instanceof Foo && ((Foo) x).y` in the expression of tokens `from` to `to`.
---@param f java-tools.concurrency.File
---@param from integer
---@param to integer
---@return table|nil
local function chain(f, from, to)
  local te = test_at(f, from)

  if not te or not f:is(te + 1, '&&') or branches(f, te + 2, to) or redundant(f, from, te) then
    return nil
  end

  local ts, want = from + 2, code.key(f, from + 2, te)
  local width = te - ts + 1
  local casts, k = {}, te + 2

  while k <= to do
    local v = k + width + 2

    if
      f:is(k, '(')
      and code.key(f, k + 1, k + width) == want
      and f:is(v - 1, ')')
      and f:is(v, f.toks[from].v)
      and not (f:is(v + 1, '.') or f:is(v + 1, '(') or f:is(v + 1, '['))
    then
      casts[#casts + 1] = { k, v }
      k = v
    end

    k = k + 1
  end

  local name = #casts > 0 and fresh_name(f, f.toks[te].v)

  if not name then
    return nil
  end

  local edits = bind(f, ts, te, { name = name, final = false })

  for _, c in ipairs(casts) do
    edits[#edits + 1] = uncast(f, c[1], c[2], name)
  end

  return code.hint(f, from, te, 'instanceof', MESSAGE, { title = TITLE, edits = edits })
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not facts.supported('instanceof_pattern', f.major, f.preview) then
    return out
  end

  for i, t in ipairs(f.toks) do
    local found

    if t.t == 'ident' and t.v == 'if' and f:is(i + 1, '(') then
      found = positive(f, i) or negated(f, i) or chain(f, i + 2, (f:pair(i + 1) or i + 2) - 1)
    elseif t.t == 'ident' and t.v == 'return' then
      local last = code.stmt_last(f, i)
      found = last and chain(f, i + 1, last - 1)
    end

    out[#out + 1] = found or nil
  end

  return out
end

return M
