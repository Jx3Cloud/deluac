---@mod java-tools.version versions and requirements
---
---@brief [[
---One place that reads versions, so every tool compares them the same way.
---
---  `parse('3.5.0-M1')`            { major = 3, minor = 5, patch = 0, pre = true }
---  `compare('3.10.0', '3.9.2')`   1, with Maven ordering: 1.0-M1 < 1.0-RC1 < 1.0 = 1.0.0.RELEASE
---  `match('3.5.0', '~> 3.2')`     true
---  `java('1.8')`                  8
---
---Requirements are clauses joined with `and` or `or`. A clause is an operator
---(`>=`, `>`, `<=`, `<`, `==`, `!=`, `~>`) and a version, or a bare version that
---means at least. Maven and Initializr ranges like `[3.2.0,4.0.0)` work too.
---@brief ]]

local M = {}

---Whether a version is safe to put in a path and a URL: it starts with a letter or digit and
---holds only letters, digits and `. _ + -`. Versions from a response or a config file go
---through this before they name a folder or a download.
---@param v any
---@return boolean
function M.safe(v)
  return type(v) == 'string' and v:match('^[%w][%w._+-]*$') ~= nil
end

---The `<release>` of a maven-metadata.xml, or nil when it is missing or not a safe version.
---@param xml string|nil
---@return string|nil
function M.maven_release(xml)
  local v = xml and xml:match('<release>([^<]+)</release>')

  return M.safe(v) and v or nil
end

---@class java-tools.Version
---@field major integer
---@field minor integer
---@field patch integer
---@field pre boolean A milestone, release candidate, snapshot or other pre-release.
---@field text string

-- Words that mean a final release, so 1.0.RELEASE equals 1.0.
local FINAL = { final = true, release = true, ga = true }

-- Maven's qualifier order. Other words sort by name.
local QUALIFIER = { alpha = 1, a = 1, beta = 2, b = 2, milestone = 3, m = 3, rc = 4, cr = 4, snapshot = 5 }

---Comparable parts: numbers as numbers, words lowercased, trailing zeros and
---final-release words dropped.
---@param v string
---@return (string|number)[]
local function parts(v)
  local out = {}

  for piece in v:gmatch('[^%.%-_+]+') do
    local num, rest = piece:match('^(%d+)(.*)$')

    if not num then
      table.insert(out, piece:lower())
    else
      table.insert(out, tonumber(num))

      if rest ~= '' then
        table.insert(out, rest:lower())
      end
    end
  end

  while #out > 1 and (out[#out] == 0 or FINAL[out[#out]]) do
    out[#out] = nil
  end

  return out
end

---@param x string
---@param y string
---@return integer
local function compare_words(x, y)
  local rx, ry = QUALIFIER[x], QUALIFIER[y]

  if rx and ry then
    return rx == ry and 0 or (rx < ry and -1 or 1)
  end

  return x == y and 0 or (x < y and -1 or 1)
end

---Compares two versions. Returns -1, 0 or 1.
---@param a string
---@param b string
---@return integer
function M.compare(a, b)
  local pa, pb = parts(a), parts(b)

  for i = 1, math.max(#pa, #pb) do
    local x, y = pa[i], pb[i]

    -- A missing number counts as 0: 1 equals 1.0, and 1.0-RC1 sorts before 1.0.
    if x == nil and type(y) == 'number' then
      x = 0
    elseif y == nil and type(x) == 'number' then
      y = 0
    end

    if x == nil then
      return 1
    elseif y == nil then
      return -1
    elseif type(x) ~= type(y) then
      return type(x) == 'number' and 1 or -1
    elseif type(x) == 'string' then
      local c = compare_words(x, y)

      if c ~= 0 then
        return c
      end
    elseif x ~= y then
      return x < y and -1 or 1
    end
  end

  return 0
end

---Whether a version is a pre-release or snapshot.
---@param v string
---@return boolean
function M.is_prerelease(v)
  local l = v:lower()

  return l:find('snapshot', 1, true) ~= nil
    or l:match('[%.%-_]?alpha') ~= nil
    or l:match('[%.%-_]?beta') ~= nil
    or l:match('[%.%-_]rc[%d%.]*') ~= nil
    or l:match('%-rc$') ~= nil
    or l:match('[%.%-_]m%d+$') ~= nil
    or l:match('[%.%-_]cr%d*$') ~= nil
    or l:match('[%.%-_]ea$') ~= nil
    or l:match('[%.%-_]preview') ~= nil
    or l:match('[%.%-_]dev') ~= nil
    or l:match('[%.%-_]b%d+$') ~= nil
end

---Major, minor and patch of a version. Nil when it doesn't start with a number.
---@param v string|nil
---@return java-tools.Version|nil
function M.parse(v)
  local major = v and v:match('^%s*v?(%d+)')

  if not major then
    return nil
  end

  local minor, patch = v:match('^%s*v?%d+%.(%d+)%.?(%d*)')

  return {
    major = tonumber(major),
    minor = tonumber(minor) or 0,
    patch = tonumber(patch) or 0,
    pre = M.is_prerelease(v),
    text = vim.trim(v),
  }
end

---Major of a version, like 3 for 3.5.0.
---@param v string|nil
---@return integer|nil
function M.major(v)
  local parsed = M.parse(v)
  return parsed and parsed.major
end

---Major of a Java version: 8 for 1.8, 21 for 21.0.2.
---@param v string|nil
---@return integer|nil
function M.java(v)
  local legacy = v and v:match('^%s*1%.(%d+)')
  return legacy and tonumber(legacy) or M.major(v)
end

---Upper bound of `~> v`: 3.2 allows up to 4.0, 3.2.1 up to 3.3.0.
---@param v string
---@return string
local function tilde_bound(v)
  local p = assert(M.parse(v), 'not a version: ' .. v)
  local dots = select(2, v:gsub('%.', ''))

  if dots >= 2 then
    return ('%d.%d.0'):format(p.major, p.minor + 1)
  end

  return ('%d.0.0'):format(p.major + 1)
end

local OPS = {
  ['>='] = function(c)
    return c >= 0
  end,
  ['>'] = function(c)
    return c > 0
  end,
  ['<='] = function(c)
    return c <= 0
  end,
  ['<'] = function(c)
    return c < 0
  end,
  ['=='] = function(c)
    return c == 0
  end,
  ['!='] = function(c)
    return c ~= 0
  end,
}

---@param v string
---@param clause string
---@return boolean
local function clause_matches(v, clause)
  local op, want = vim.trim(clause):match('^([<>=!~]*)%s*(%S+)$')

  if not want then
    error('not a version requirement: ' .. clause)
  end

  if op == '~>' then
    return M.compare(v, want) >= 0 and M.compare(v, tilde_bound(want)) < 0
  end

  local test = OPS[op == '' and '>=' or op == '=' and '==' or op]

  if not test then
    error('unknown operator ' .. op .. ' in ' .. clause)
  end

  return test(M.compare(v, want))
end

---@param v string
---@param range string like [3.2.0,4.0.0) or (,2.0]
---@return boolean
local function range_matches(v, range)
  local lo_b, lo, hi, hi_b = range:match('^([%[%(])%s*([^,]*)%s*,%s*([^%]%)]*)%s*([%]%)])$')

  if not lo_b then
    local exact = range:match('^%[%s*([^,%]]+)%s*%]$')
    return exact ~= nil and M.compare(v, exact) == 0
  end

  if lo ~= '' then
    local c = M.compare(v, lo)

    if c < 0 or (c == 0 and lo_b == '(') then
      return false
    end
  end

  if hi ~= '' then
    local c = M.compare(v, hi)

    if c > 0 or (c == 0 and hi_b == ')') then
      return false
    end
  end

  return true
end

---Whether a version meets a requirement. No requirement matches everything.
---@param v string
---@param requirement string|nil
---@return boolean
function M.match(v, requirement)
  if not requirement or vim.trim(requirement) == '' then
    return true
  end

  requirement = vim.trim(requirement)

  if requirement:match('^[%[%(]') then
    return range_matches(v, requirement)
  end

  for alternative in (requirement .. ' or '):gmatch('(.-)%s+or%s+') do
    local all = true

    for clause in (alternative .. ' and '):gmatch('(.-)%s+and%s+') do
      if not clause_matches(v, clause) then
        all = false
        break
      end
    end

    if all then
      return true
    end
  end

  return false
end

return M
