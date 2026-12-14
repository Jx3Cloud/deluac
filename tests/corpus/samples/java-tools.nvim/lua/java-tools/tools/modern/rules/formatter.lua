---@mod java-tools.tools.modern.rules.formatter SimpleDateFormat rewrites
---
---@brief [[
---A `private` field or a local `SimpleDateFormat` with a literal pattern that is only used to
---`format` a `java.util.Date` becomes a `DateTimeFormatter` (Java 8):
---
---  `new SimpleDateFormat("yyyy-MM-dd")`  ->  `DateTimeFormatter.ofPattern("yyyy-MM-dd")`
---  `f.format(date)`  ->  `f.format(Instant.ofEpochMilli(date.getTime()).atZone(ZoneId.systemDefault()))`
---
---`getTime` is used and not `toInstant`, which a `java.sql.Date` refuses. A `SimpleDateFormat`
---shared between threads corrupts its output, a `DateTimeFormatter` is immutable and safe.
---
---Only the pattern letters that mean the same in both are taken: `y M d H h m s a E z Z` in
---the lengths where they agree, `SSS`, quoted text and plain punctuation. Everything else
---keeps the `SimpleDateFormat`, among them `u`, `Y`, `F`, `k`, `K`, `W`, `w`, `D`, `X`, `L`. So
---does any use but `format`, such as `parse`, `setTimeZone`, `setLenient`, `applyPattern`,
---`clone`, or a format that is passed on, and a locale given to the constructor.
---@brief ]]

local code = require('java-tools.tools.modern.code')
local facts = require('java-tools.tools.modern.facts')
local locals = require('java-tools.tools.modern.locals')

local M = {}

local FORMAT = 'java.text.SimpleDateFormat'
local DATE = 'java.util.Date'
local NEEDED = { 'java.time.format.DateTimeFormatter', 'java.time.Instant', 'java.time.ZoneId' }

-- The longest run of each pattern letter that both APIs read the same. `S` is only fine as `SSS`.
local RUNS = { y = 4, M = 4, d = 2, H = 2, h = 2, m = 2, s = 2, E = 4, a = 1, z = 4, Z = 3 }
local PUNCTUATION = ' -/:.,()_'

---Whether a pattern means the same to `SimpleDateFormat` and `DateTimeFormatter`.
---@param pattern string
---@return boolean
local function same(pattern)
  local i = 1

  while i <= #pattern do
    local c = pattern:sub(i, i)

    if c == "'" then
      local close = pattern:find("'", i + 1, true)

      while close and pattern:sub(close + 1, close + 1) == "'" do
        close = pattern:find("'", close + 2, true)
      end

      i = close and close + 1 or #pattern + 2
    elseif c:find('%a') then
      local run = #pattern:match('^' .. c .. '+', i)

      if not (RUNS[c] and run <= RUNS[c] or c == 'S' and run == 3) then
        return false
      end

      i = i + run
    elseif PUNCTUATION:find(c, 1, true) then
      i = i + 1
    else
      return false
    end
  end

  return i == #pattern + 1
end

---The `x` of `name.format(x)`, as the text that formats it with a `DateTimeFormatter`, and
---how many `Date` names the text no longer has.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@return string|nil text, integer|nil gone
local function argument(f, a, b)
  local zone = '.atZone(ZoneId.systemDefault())'

  if a == b and f:name(a) and f:type_before(f.toks[a].v, a) == 'Date' and not f:is(a - 1, '.') then
    return ('Instant.ofEpochMilli(%s.getTime())%s'):format(f.toks[a].v, zone), 0
  elseif b == a + 3 and f:seq(a, 'new', 'Date', '(', ')') then
    return 'Instant.now()' .. zone, 1
  end
end

---The edits of the uses, nil when one is not a `format` of a date.
---@param f java-tools.concurrency.File
---@param uses integer[]
---@return table[]|nil edits, integer|nil gone
local function formats(f, uses)
  local edits, gone = {}, 0

  for _, j in ipairs(uses) do
    local args = f:is(j + 1, '.') and f:seq(j + 2, 'format', '(') and f:args(j + 3)
    local text, count

    if args and #args == 1 then
      text, count = argument(f, args[1][1], args[1][2])
    end

    if not text then
      return nil
    end

    edits[#edits + 1] = f:replace(args[1][1], args[1][2], text)
    gone = gone + count
  end

  return edits, gone
end

---The fix for the declaration at the `SimpleDateFormat` token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@param field boolean
---@return table|nil
local function convert(f, k, field)
  local d = locals.decl(f, k, field)
  local text = d and f:seq(d.init_s, 'new', 'SimpleDateFormat', '(') and f.toks[d.init_s + 3]

  if not (text and text.t == 'string' and f:seq(d.init_s + 4, ')', ';') and same(text.v) and not text.v:find('\\')) then
    return nil
  end

  local uses, dotted = locals.uses(f, d)
  local edits, gone = formats(f, uses)

  if dotted or #uses == 0 or not edits then
    return nil
  end

  edits[#edits + 1] = f:replace(d.type, d.type, 'DateTimeFormatter')
  edits[#edits + 1] =
    f:replace(d.init_s, d.init_s + 4, ('DateTimeFormatter.ofPattern(%s)'):format(f:slice(d.init_s + 3, d.init_s + 3)))
  edits[#edits + 1] = locals.drop_import(f, FORMAT, 2)
  edits[#edits + 1] = locals.drop_import(f, DATE, gone)

  local shared = d.field and 'A shared SimpleDateFormat breaks under concurrent use, '
    or 'A SimpleDateFormat is not thread safe, '

  return code.hint(f, d.type, d.name_tok, 'date-formatter', shared .. 'DateTimeFormatter is immutable', {
    title = 'Use DateTimeFormatter',
    edits = edits,
    imports = NEEDED,
    bulk = false,
  })
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not facts.supported('java_time', f.major, f.preview) or not f.text:find('SimpleDateFormat', 1, true) then
    return out
  end

  if not (locals.resolves(f, FORMAT) and locals.resolves(f, DATE) and locals.free(f, NEEDED)) then
    return out
  end

  for _, k in ipairs(f:positions('SimpleDateFormat')) do
    if not f:is(k - 1, '.') and not f:is(k - 1, 'new') then
      out[#out + 1] = convert(f, k, f:method_of(k) == nil) or nil
    end
  end

  return out
end

return M
