---@mod java-tools.tools.modern.rules.calendar Calendar rewrites
---
---@brief [[
---A local `Calendar c = Calendar.getInstance();` that is only read with `c.get(Calendar.X)`
---becomes a `LocalDateTime`, or a `LocalDate` when no hour, minute or second is read (Java 8):
---
---  YEAR              `c.getYear()`
---  MONTH             `c.getMonthValue() - 1`, Calendar counts months from zero. The usual
---                    `c.get(Calendar.MONTH) + 1` becomes just `c.getMonthValue()`
---  DAY_OF_MONTH      `c.getDayOfMonth()`
---  HOUR_OF_DAY      `c.getHour()`
---  MINUTE, SECOND    `c.getMinute()`, `c.getSecond()`
---  DAY_OF_WEEK       `c.getDayOfWeek().getValue() % 7 + 1`, since a Calendar week starts on
---                    Sunday as 1 and a java.time week on Monday as 1
---
---Both read the clock in the default zone. The default calendar is assumed to be the
---Gregorian one. Anything else done with the calendar keeps it: `set`, `add`, `roll`,
---`getTime`, `setTime`, a zone or a locale given to `getInstance`, other fields, passing it on,
---and a lambda or an inner class using it.
---@brief ]]

local code = require('java-tools.tools.modern.code')
local facts = require('java-tools.tools.modern.facts')
local locals = require('java-tools.tools.modern.locals')

local M = {}

local CALENDAR = 'java.util.Calendar'

---Calendar fields by the java.time getter that reads the same value, and the types that have it.
local FIELDS = {
  YEAR = { 'getYear()', date = true },
  MONTH = { 'getMonthValue()', date = true },
  DAY_OF_MONTH = { 'getDayOfMonth()', date = true },
  DAY_OF_WEEK = { 'getDayOfWeek().getValue()', date = true },
  HOUR_OF_DAY = { 'getHour()' },
  MINUTE = { 'getMinute()' },
  SECOND = { 'getSecond()' },
}

-- Tokens before a read that leave it alone, so `x * c.get(...)` is not rewritten without parentheses.
local OPEN_BEFORE = { ['='] = true, ['('] = true, [','] = true, ['return'] = true }
local OPEN_AFTER = { [';'] = true, [')'] = true, [','] = true }
local TIGHTER = { ['*'] = true, ['/'] = true, ['%'] = true }

---Whether token `i` is one of `values`.
---@param f java-tools.concurrency.File
---@param i integer
---@param values table<string, boolean>
---@return boolean
local function among(f, i, values)
  local t = f.toks[i]

  return t ~= nil and (t.t == 'op' or t.t == 'ident') and values[t.v] == true
end

---The read `c.get(Calendar.FIELD)` at the name token `j`, as the last token it covers and what
---replaces it.
---@param f java-tools.concurrency.File
---@param j integer
---@param name string
---@return integer|nil last, string|nil text
local function read(f, j, name)
  local field = f:name(j + 6)
  local info = field and FIELDS[field]
  local plain = f:seq(j + 1, '.', 'get', '(', 'Calendar', '.') and f:is(j + 7, ')')

  if not (info and plain) then
    return nil
  end

  local last = j + 7
  local open = among(f, j - 1, OPEN_BEFORE)
  local safe = open and among(f, last + 1, OPEN_AFTER)
  local text = ('%s.%s'):format(name, info[1])
  local plus_one = f:is(last + 1, '+') and f.toks[last + 2] and f.toks[last + 2].v == '1'

  if field == 'MONTH' and open and plus_one and not among(f, last + 3, TIGHTER) then
    return last + 2, ('%s.getMonthValue()'):format(name)
  end

  if field == 'MONTH' then
    text = text .. ' - 1'
  elseif field == 'DAY_OF_WEEK' then
    text = text .. ' % 7 + 1'
  end

  return last, (field == 'MONTH' or field == 'DAY_OF_WEEK') and not safe and ('(%s)'):format(text) or text
end

---The fix for the local declared at the `Calendar` token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@return table|nil
local function convert(f, k)
  local d = locals.decl(f, k)

  if not (d and f:seq(d.init_s, 'Calendar', '.', 'getInstance', '(', ')') and d.last == d.init_s + 5) then
    return nil
  end

  local uses = locals.uses(f, d)

  if #uses == 0 or locals.captured(f, d, uses) then
    return nil
  end

  local edits, date = {}, true

  for _, j in ipairs(uses) do
    local last, text = read(f, j, d.name)

    if not last then
      return nil
    end

    date = date and FIELDS[f:name(j + 6)].date == true
    edits[#edits + 1] = f:replace(j, last, text)
  end

  local ty = date and 'LocalDate' or 'LocalDateTime'
  local covered = 2 + #uses

  edits[#edits + 1] = f:replace(d.type, d.type, ty)
  edits[#edits + 1] = f:replace(d.init_s, d.last - 1, ty .. '.now()')
  edits[#edits + 1] = locals.drop_import(f, CALENDAR, covered)

  return code.hint(
    f,
    d.type,
    d.name_tok,
    'calendar-local',
    'Only date fields are read from this Calendar, ' .. ty .. ' reads them',
    {
      title = 'Use ' .. ty,
      edits = edits,
      imports = { 'java.time.' .. ty },
      bulk = false,
    }
  )
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not facts.supported('java_time', f.major, f.preview) or not f.text:find('Calendar', 1, true) then
    return out
  end

  if not locals.resolves(f, CALENDAR) or not locals.free(f, { 'java.time.LocalDate', 'java.time.LocalDateTime' }) then
    return out
  end

  for _, k in ipairs(f:positions('Calendar')) do
    out[#out + 1] = not f:is(k - 1, '.') and convert(f, k) or nil
  end

  return out
end

return M
