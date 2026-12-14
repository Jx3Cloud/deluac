---@mod java-tools.tools.jpa.derived.names words and parts of derived query method names
---
---@brief [[
---The subjects, operators and suffixes of Spring Data method names, and the splitting of
---a name into its criteria, operators and ordering.
---@brief ]]

local M = {}

M.SUBJECTS = { 'find', 'read', 'get', 'query', 'search', 'stream', 'count', 'exists', 'delete', 'remove' }

---Longest first, so `LessThanEqual` wins over `LessThan`.
M.OPERATORS = {
  'IsNotEmpty',
  'NotEmpty',
  'IsEmpty',
  'Empty',
  'IsNotNull',
  'NotNull',
  'IsNull',
  'Null',
  'IsLessThanEqual',
  'LessThanEqual',
  'IsLessThan',
  'LessThan',
  'IsGreaterThanEqual',
  'GreaterThanEqual',
  'IsGreaterThan',
  'GreaterThan',
  'IsBefore',
  'Before',
  'IsAfter',
  'After',
  'IsBetween',
  'Between',
  'IsNotLike',
  'NotLike',
  'IsLike',
  'Like',
  'IsStartingWith',
  'StartingWith',
  'StartsWith',
  'IsEndingWith',
  'EndingWith',
  'EndsWith',
  'IsNotContaining',
  'NotContaining',
  'IsContaining',
  'Containing',
  'Contains',
  'IsNotIn',
  'NotIn',
  'IsIn',
  'In',
  'IsTrue',
  'True',
  'IsFalse',
  'False',
  'Exists',
  'Matches',
  'Regex',
  'IsWithin',
  'Within',
  'IsNear',
  'Near',
  'IsNot',
  'Not',
  'Equals',
  'Is',
}

local SUFFIXES = { 'AllIgnoringCase', 'AllIgnoreCase', 'IgnoringCase', 'IgnoreCase' }

---Splits a criteria part into its property and operator: `NameIgnoreCase` gives `Name`, `IgnoreCase`.
---@param part string
---@return string property, string|nil operator
function M.split_operator(part)
  local suffix = ''

  for _, s in ipairs(SUFFIXES) do
    if part:sub(-#s) == s and #part > #s then
      suffix = s
      part = part:sub(1, -#s - 1)
      break
    end
  end

  for _, op in ipairs(M.OPERATORS) do
    if part:sub(-#op) == op and #part > #op then
      return part:sub(1, -#op - 1), op .. suffix
    end
  end

  return part, suffix ~= '' and suffix or nil
end

---Splits on And/Or not preceded by a lowercase letter that would make it part of a word.
---`OrderBy` is left alone by the caller.
---@param s string
---@return { text: string, start: integer }[]
function M.split_criteria(s)
  local parts = {}
  local start = 1
  local i = 1

  while i <= #s do
    local and_ = s:sub(i, i + 2) == 'And' and (s:sub(i + 3, i + 3):match('%u') or i + 3 > #s)
    local or_ = s:sub(i, i + 1) == 'Or' and (s:sub(i + 2, i + 2):match('%u') or i + 2 > #s)

    if i > start and (and_ or or_) then
      parts[#parts + 1] = { text = s:sub(start, i - 1), start = start }
      i = i + (and_ and 3 or 2)
      start = i
    else
      i = i + 1
    end
  end

  parts[#parts + 1] = { text = s:sub(start), start = start }

  return parts
end

---Splits what follows `OrderBy` into its properties and directions: `AuthorDescYearAsc` gives
---`Author` descending and `Year` ascending.
---@param order string
---@return { property: string, start: integer, desc: boolean }[]
function M.order_parts(order)
  local out = {}
  local i = 1

  while i <= #order do
    local seg_end = #order
    local dir_len = 0
    local desc = false
    local a = order:find('Asc', i, true)
    local d = order:find('Desc', i, true)
    local cut

    if a and (not d or a < d) and (order:sub(a + 3, a + 3) == '' or order:sub(a + 3, a + 3):match('%u')) then
      cut, dir_len = a, 3
    elseif d and (order:sub(d + 4, d + 4) == '' or order:sub(d + 4, d + 4):match('%u')) then
      cut, dir_len, desc = d, 4, true
    end

    if cut then
      seg_end = cut - 1
    end

    local prop = order:sub(i, seg_end)

    if prop ~= '' then
      out[#out + 1] = { property = prop, start = i, desc = desc }
    end

    i = seg_end + 1 + dir_len
  end

  return out
end

return M
