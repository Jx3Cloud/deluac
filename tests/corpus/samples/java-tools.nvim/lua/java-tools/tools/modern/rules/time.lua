---@mod java-tools.tools.modern.rules.time java.util.Date rewrites
---
---@brief [[
---`java.util.Date` is mutable and carries a zone, so it is only replaced where nothing else
---can see it or change it (Java 8). Only the JDK's `java.util.Date` counts, never
---`java.sql.Date` or `Timestamp`, and nothing that sits in a field.
---
---  `new Date().getTime()` becomes `System.currentTimeMillis()`.
---
---  A local `Date d = new Date();` or `new Date(millis)` becomes an `Instant` when its only
---  uses are `d.getTime()` and `before`, `after`, `compareTo` and `equals` against another
---  local that is converted with it. `getTime` becomes `toEpochMilli`, `before` and `after`
---  become `isBefore` and `isAfter`. A `compareTo` is only taken when its result is compared
---  with 0, since `Instant` does not promise -1, 0 and 1. Concatenating the date, printing it,
---  passing it on, returning it, storing it, changing it or using it in a lambda or an inner
---  class keeps it a `Date`.
---
---  When a pair of dates is compared, `new Date()` becomes
---  `Instant.ofEpochMilli(System.currentTimeMillis())`, because a `Date` only has
---  milliseconds and `Instant.now()` would tell two calls in the same millisecond apart.
---@brief ]]

local code = require('java-tools.tools.modern.code')
local facts = require('java-tools.tools.modern.facts')
local locals = require('java-tools.tools.modern.locals')

local M = {}

local DATE = 'java.util.Date'
local INSTANT = 'java.time.Instant'

local MESSAGE = 'This Date is only read as milliseconds or compared, an Instant does the same and cannot be changed'

local COMPARE = { before = 'isBefore', after = 'isAfter', equals = 'equals', compareTo = 'compareTo' }
local WHOLE = { long = true, int = true, short = true, Long = true, Integer = true }
local CALC = { ['+'] = true, ['-'] = true, ['*'] = true, ['/'] = true, ['('] = true, [')'] = true }
local RELATIONS = { ['=='] = true, ['!='] = true, ['<='] = true, ['<'] = true }

---Whether tokens `a` to `b` are a whole number: literals, whole number names, sums, products
---and `System.currentTimeMillis()`.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@return boolean
local function millis(f, a, b)
  local k = a

  while k <= b do
    local t = f.toks[k]

    if f:seq(k, 'System', '.', 'currentTimeMillis', '(', ')') then
      k = k + 4
    elseif t.t == 'number' then
      if not t.v:find('^[%d_]+[lL]?$') then
        return false
      end
    elseif t.t == 'ident' then
      if f:is(k - 1, '.') or not WHOLE[locals.number_type(f, t.v, k) or ''] then
        return false
      end
    elseif not (t.t == 'op' and CALC[t.v]) then
      return false
    end

    k = k + 1
  end

  return a <= b
end

---Whether the call `compareTo(...)` closed at token `close` is compared with 0.
---@param f java-tools.concurrency.File
---@param close integer
---@return boolean
local function against_zero(f, close)
  local op = f.toks[close + 1]
  local at = close + 2

  if op and op.t == 'op' and op.v == '>' and f:is(close + 2, '=') then
    at = close + 3
  elseif not (op and op.t == 'op' and (RELATIONS[op.v] or op.v == '>')) then
    return false
  end

  return f.toks[at] ~= nil and f.toks[at].t == 'number' and f.toks[at].v == '0'
end

---What the use of a name at token `j` needs: the edit it gets and the other name it is
---compared with. Nil when the use is not one that an `Instant` does the same.
---@param f java-tools.concurrency.File
---@param j integer
---@return { edit?: table, dep?: string }|nil
local function use(f, j)
  local method = f:name(j + 2)

  if f:is(j + 1, '.') and method == 'getTime' and f:seq(j + 3, '(', ')') then
    return { edit = f:replace(j + 2, j + 2, 'toEpochMilli') }
  elseif f:is(j + 1, '.') and COMPARE[method or ''] and f:is(j + 3, '(') and f:name(j + 4) and f:is(j + 5, ')') then
    if method == 'compareTo' and not against_zero(f, j + 5) then
      return nil
    end

    return { edit = f:replace(j + 2, j + 2, COMPARE[method]), dep = f.toks[j + 4].v, compares = true }
  end

  local receiver = f:name(j - 4)

  if f:is(j - 1, '(') and f:is(j + 1, ')') and COMPARE[f:name(j - 2) or ''] and f:is(j - 3, '.') and receiver then
    return { dep = receiver, compares = true }
  end
end

---A local `Date` declaration and what its uses ask for. Nil when it cannot be an `Instant`.
---@param f java-tools.concurrency.File
---@param k integer Token of `Date`.
---@return table|nil
local function candidate(f, k)
  local d = locals.decl(f, k)

  if not (d and f:is(d.init_s, 'new') and f:seq(d.init_s + 1, 'Date', '(') and f:pair(d.init_s + 2) == d.last - 1) then
    return nil
  end

  local args = f:args(d.init_s + 2)

  if #args > 1 or #args == 1 and not millis(f, args[1][1], args[1][2]) then
    return nil
  end

  local uses = locals.uses(f, d)

  d.args, d.edits, d.deps, d.ok = args[1], {}, {}, #uses > 0 and not locals.captured(f, d, uses)

  for _, j in ipairs(uses) do
    local u = d.ok and use(f, j)

    d.ok = d.ok and u ~= nil

    if u then
      d.edits[#d.edits + 1] = u.edit
      d.compares = d.compares or u.compares
      d.deps[#d.deps + 1] = u.dep and { name = u.dep, at = j } or nil
    end
  end

  return d
end

---Marks every candidate that depends on a name which is not a candidate in scope, until
---nothing changes, so a pair of dates is converted together or not at all. What is left
---gets `links` to the candidates it is compared with.
---@param list table[]
local function settle(list)
  local by, taken = {}, {}

  for _, d in ipairs(list) do
    local key = d.method.body_s .. ':' .. d.name

    taken[key] = taken[key] ~= nil
    by[key] = d
  end

  local function find(d, name)
    return by[d.method.body_s .. ':' .. name]
  end

  for _, d in ipairs(list) do
    d.ok = d.ok and not taken[d.method.body_s .. ':' .. d.name]
  end

  local changed = true

  while changed do
    changed = false

    for _, d in ipairs(list) do
      for _, dep in ipairs(d.ok and d.deps or {}) do
        local e = find(d, dep.name)

        if d.ok and not (e and e.ok and e.last < dep.at and dep.at <= e.scope_e) then
          d.ok, changed = false, true
        end
      end
    end
  end

  for _, d in ipairs(list) do
    d.links = vim.tbl_map(function(dep)
      return find(d, dep.name)
    end, d.ok and d.deps or {})
  end
end

---The candidates that are compared with each other, as groups.
---@param list table[] Settled candidates.
---@return table[][]
local function groups(list)
  local out, seen, rev = {}, {}, {}

  for _, d in ipairs(list) do
    for _, e in ipairs(d.ok and d.links or {}) do
      rev[e] = rev[e] or {}
      rev[e][#rev[e] + 1] = d
    end
  end

  for _, d in ipairs(list) do
    if d.ok and not seen[d] then
      local group, queue = {}, { d }

      seen[d] = true

      while #queue > 0 do
        local x = table.remove(queue)

        group[#group + 1] = x

        for _, y in ipairs(vim.list_extend(vim.list_extend({}, x.links or {}), rev[x] or {})) do
          if not seen[y] then
            seen[y] = true
            queue[#queue + 1] = y
          end
        end
      end

      table.sort(group, function(a, b)
        return a.type < b.type
      end)

      out[#out + 1] = group
    end
  end

  return out
end

---The fix that turns a group of dates into instants.
---@param f java-tools.concurrency.File
---@param group table[]
---@return table
local function convert(f, group)
  local exact = #group > 1
  local edits = {}

  for _, d in ipairs(group) do
    local init = 'Instant.now()'

    if d.args then
      init = ('Instant.ofEpochMilli(%s)'):format(f:slice(d.args[1], d.args[2]))
    elseif exact or d.compares then
      init = 'Instant.ofEpochMilli(System.currentTimeMillis())'
    end

    edits[#edits + 1] = f:replace(d.type, d.type, 'Instant')
    edits[#edits + 1] = f:replace(d.init_s, d.last - 1, init)
    vim.list_extend(edits, d.edits)
  end

  edits[#edits + 1] = locals.drop_import(f, DATE, 2 * #group)

  local first = group[1]
  local fix = { title = 'Use Instant', edits = edits, imports = { INSTANT }, bulk = false }

  return code.hint(f, first.type, first.name_tok, 'date-instant', MESSAGE, fix)
end

---`new Date().getTime()` at the `new` token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@return table|nil
local function now(f, k)
  if not (f:seq(k, 'new', 'Date', '(', ')', '.', 'getTime', '(', ')') and not f:is(k - 1, '.')) then
    return nil
  end

  local edits = { f:replace(k, k + 7, 'System.currentTimeMillis()'), locals.drop_import(f, DATE, 1) }

  return code.hint(f, k, k + 7, 'date-millis', 'System.currentTimeMillis() is the same without a Date', {
    title = 'Use System.currentTimeMillis()',
    edits = edits,
  })
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not facts.supported('java_time', f.major, f.preview) or not f.text:find('Date', 1, true) then
    return out
  end

  if not locals.resolves(f, DATE) then
    return out
  end

  local list = {}

  for _, k in ipairs(f:positions('Date')) do
    local found = f:is(k - 1, 'new') and now(f, k - 1)

    out[#out + 1] = found or nil
    list[#list + 1] = not f:is(k - 1, '.') and candidate(f, k) or nil
  end

  if #list == 0 or not locals.free(f, { INSTANT }) then
    return out
  end

  settle(list)

  for _, group in ipairs(groups(list)) do
    out[#out + 1] = convert(f, group)
  end

  return out
end

return M
