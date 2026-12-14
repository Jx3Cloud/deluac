---@mod java-tools.tools.logging.check.declarations how loggers are declared
---
---@brief [[
---Two things about a `Logger` field: it should be `private static final`, and it should
---be the logger of its own class. `getLogger(Other.class)` is nearly always a copied line,
---and puts the class's output under another name. A logger made with `getClass()` is
---left alone, since logging under the runtime class is what it is for.
---@brief ]]

local analysis = require('java-tools.tools.concurrency.analysis')
local code = require('java-tools.tools.modern.code')

local M = {}

local MODIFIERS = {
  public = true,
  protected = true,
  private = true,
  static = true,
  final = true,
  transient = true,
  volatile = true,
}

---The `getLogger(...)` call that initializes the field named at token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@return integer|nil open Token of its `(`.
local function factory(f, k)
  if f:is(k + 1, '=') and f:is(k + 2, 'LoggerFactory') and f:seq(k + 3, '.', 'getLogger', '(') then
    return k + 5
  end
end

---Token range of a class literal's class name in `Name.class` or `a.b.Name.class`.
---@param f java-tools.concurrency.File
---@param open integer
---@return integer|nil first, integer|nil last
local function class_literal(f, open)
  local close = f:pair(open)

  if close and f:is(close - 1, 'class') and f:is(close - 2, '.') and close - 3 > open then
    local last, first = close - 3, close - 3

    while f:is(first - 1, '.') and f:name(first - 2) do
      first = first - 2
    end

    return first, last
  end
end

---@param f java-tools.concurrency.File
---@param ty java-tools.java.Type
---@param field java-tools.java.Field
---@param out table[]
local function check_field(f, ty, field, out)
  local k = code.tok_index(f, field.s)
  local open = factory(f, k)

  if open and (f:seq(open + 1, 'getClass', '(') or f:seq(open + 1, 'this', '.', 'getClass', '(')) then
    return
  end

  local first, last = nil, nil

  if open then
    first, last = class_literal(f, open)
  end

  if first and f:slice(first, last):match('[^.]+$') ~= ty.name then
    out[#out + 1] = f:problem(
      first,
      last,
      analysis.WARN,
      'logging.logger-class',
      ('This logger is for %s, not %s.'):format(f:slice(first, last), ty.name),
      { title = 'Use ' .. ty.name .. '.class', edits = { f:replace(first, last, ty.name) }, bulk = true }
    )
  end

  local inner = ty.outer and not ty.modifiers.static and ty.kind == 'class' and (f.major or 0) < 16

  local fixed = field.modifiers.private and field.modifiers.static and field.modifiers.final

  if ty.kind == 'interface' or inner or fixed then
    return
  end

  local named = k - 1

  while f:is(named - 1, '.') and f:name(named - 2) do
    named = named - 2
  end

  local from = named

  while f.toks[from - 1] and MODIFIERS[f.toks[from - 1].v] do
    from = from - 1
  end

  local declared = f:slice(named, k - 1)

  out[#out + 1] =
    f:problem(from, k - 1, analysis.INFO, 'logging.logger-field', 'A logger should be private static final.', {
      title = 'Make the logger private static final',
      edits = { f:replace(from, k - 1, 'private static final ' .. declared) },
      bulk = true,
    })
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not f.text:find('Logger', 1, true) then
    return out
  end

  for _, ty in ipairs(f:parsed().all_types) do
    for _, field in ipairs(ty.fields) do
      if field.type == 'Logger' or field.type == 'org.slf4j.Logger' then
        check_field(f, ty, field, out)
      end
    end
  end

  return out
end

return M
