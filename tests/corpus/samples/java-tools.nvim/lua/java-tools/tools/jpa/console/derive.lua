---@mod java-tools.tools.jpa.console.derive Spring Data method names as JPQL
---
---@brief [[
---Turns a derived query method like `findByAuthorContainingAndYearGreaterThan` into the
---JPQL Spring Data would run for it, using the same reading of the name as the checks in
---|java-tools.tools.jpa.derived|: criteria, operators, `Distinct`, `Top3`, `First` and
---`OrderBy`. Methods that delete are refused, since the console only reads.
---
---Values are numbered `?1`, `?2`... in the order of the method arguments.
---@brief ]]

local derived = require('java-tools.tools.jpa.derived')

local M = {}

local ALIAS = 'e'

---How an operator compares: the JPQL after the property, with `%s` for each value, and
---how many values it takes.
---@type table<string, { jpql: string, values: integer }>
local COMPARE = {
  [''] = { jpql = '= %s', values = 1 },
  Is = { jpql = '= %s', values = 1 },
  Equals = { jpql = '= %s', values = 1 },
  Not = { jpql = '<> %s', values = 1 },
  IsNot = { jpql = '<> %s', values = 1 },
  LessThan = { jpql = '< %s', values = 1 },
  IsLessThan = { jpql = '< %s', values = 1 },
  Before = { jpql = '< %s', values = 1 },
  IsBefore = { jpql = '< %s', values = 1 },
  LessThanEqual = { jpql = '<= %s', values = 1 },
  IsLessThanEqual = { jpql = '<= %s', values = 1 },
  GreaterThan = { jpql = '> %s', values = 1 },
  IsGreaterThan = { jpql = '> %s', values = 1 },
  After = { jpql = '> %s', values = 1 },
  IsAfter = { jpql = '> %s', values = 1 },
  GreaterThanEqual = { jpql = '>= %s', values = 1 },
  IsGreaterThanEqual = { jpql = '>= %s', values = 1 },
  Between = { jpql = 'between %s and %s', values = 2 },
  IsBetween = { jpql = 'between %s and %s', values = 2 },
  Like = { jpql = 'like %s', values = 1 },
  IsLike = { jpql = 'like %s', values = 1 },
  NotLike = { jpql = 'not like %s', values = 1 },
  IsNotLike = { jpql = 'not like %s', values = 1 },
  StartingWith = { jpql = "like concat(%s, '%%')", values = 1 },
  IsStartingWith = { jpql = "like concat(%s, '%%')", values = 1 },
  StartsWith = { jpql = "like concat(%s, '%%')", values = 1 },
  EndingWith = { jpql = "like concat('%%', %s)", values = 1 },
  IsEndingWith = { jpql = "like concat('%%', %s)", values = 1 },
  EndsWith = { jpql = "like concat('%%', %s)", values = 1 },
  Containing = { jpql = "like concat('%%', %s, '%%')", values = 1 },
  IsContaining = { jpql = "like concat('%%', %s, '%%')", values = 1 },
  Contains = { jpql = "like concat('%%', %s, '%%')", values = 1 },
  NotContaining = { jpql = "not like concat('%%', %s, '%%')", values = 1 },
  IsNotContaining = { jpql = "not like concat('%%', %s, '%%')", values = 1 },
  In = { jpql = 'in (%s)', values = 1 },
  IsIn = { jpql = 'in (%s)', values = 1 },
  NotIn = { jpql = 'not in (%s)', values = 1 },
  IsNotIn = { jpql = 'not in (%s)', values = 1 },
  Null = { jpql = 'is null', values = 0 },
  IsNull = { jpql = 'is null', values = 0 },
  NotNull = { jpql = 'is not null', values = 0 },
  IsNotNull = { jpql = 'is not null', values = 0 },
  Empty = { jpql = 'is empty', values = 0 },
  IsEmpty = { jpql = 'is empty', values = 0 },
  NotEmpty = { jpql = 'is not empty', values = 0 },
  IsNotEmpty = { jpql = 'is not empty', values = 0 },
  True = { jpql = '= true', values = 0 },
  IsTrue = { jpql = '= true', values = 0 },
  False = { jpql = '= false', values = 0 },
  IsFalse = { jpql = '= false', values = 0 },
}

local COLLECTIONS = { OneToMany = true, ManyToMany = true }

---The path of a property from the root alias. A collection on the way needs a join.
---@param path java-tools.index.Attribute[]
---@param joins string[] Join clauses so far.
---@param joined table<string, string> Alias of each joined path.
---@return string
local function expression(path, joins, joined)
  local from = ALIAS

  for i, attr in ipairs(path) do
    local step = from .. '.' .. attr.name

    if COLLECTIONS[attr.relation] and i < #path then
      if not joined[step] then
        joined[step] = 'j' .. (#joins + 1)
        joins[#joins + 1] = ('join %s %s'):format(step, joined[step])
      end

      from = joined[step]
    else
      from = step
    end
  end

  return from
end

---Splits the name after its subject: `FindDistinctTop3By` gives distinct and a limit.
---@param name string
---@param subject string
---@return { distinct: boolean, limit?: integer, criteria: string, order?: string }|nil
local function split(name, subject)
  local by = name:find('By', #subject + 1, true)

  if not by then
    return nil
  end

  local between = name:sub(#subject + 1, by - 1)
  local rest = name:sub(by + 2)
  local order_at = rest:find('OrderBy', 1, true)
  local top = between:match('Top(%d*)') or between:match('First(%d*)')

  return {
    distinct = between:find('Distinct', 1, true) ~= nil,
    limit = top and (tonumber(top) or 1) or nil,
    criteria = order_at and rest:sub(1, order_at - 1) or rest,
    order = order_at and rest:sub(order_at + 7) or nil,
  }
end

---One criterion as JPQL, numbering its values from `first`.
---@param path java-tools.index.Attribute[]
---@param operator string|nil
---@param first integer
---@param joins string[]
---@param joined table<string, string>
---@return string|nil jpql, integer values, string|nil err
local function criterion(path, operator, first, joins, joined)
  local ignore_case = operator ~= nil and operator:find('Ignor', 1, true) ~= nil
  local op = operator and operator:gsub('All', ''):gsub('Ignor%a*Case$', '') or ''
  local spec = COMPARE[op]

  if not spec then
    return nil, 0, ("The operator '%s' has no JPQL form to run here"):format(op)
  end

  local left = expression(path, joins, joined)
  local args = {}

  for k = 1, spec.values do
    args[k] = '?' .. (first + k - 1)
  end

  if ignore_case then
    left = 'upper(' .. left .. ')'

    for k, a in ipairs(args) do
      args[k] = 'upper(' .. a .. ')'
    end
  end

  return ('%s %s'):format(left, spec.jpql:format(unpack(args))), spec.values
end

---@class java-tools.jpa.Derived
---@field jpql string
---@field labels string[] One per value, in the order of the arguments.
---@field limit? integer

---The JPQL of a derived query method, or why it is none.
---@param model java-tools.index.Model
---@param ent java-tools.index.Entity
---@param name string
---@return java-tools.jpa.Derived|nil, string|nil err
function M.jpql(model, ent, name)
  local checked = derived.check(model, ent, name)

  if not checked then
    return nil, name .. ' is not a derived query method'
  end

  if checked.subject == 'delete' or checked.subject == 'remove' then
    return nil, name .. ' deletes data, and the console only reads'
  end

  if not checked.ok then
    return nil, checked.problems[1].message
  end

  local parts = split(name, checked.subject)
  local joins, joined, labels = {}, {}, {}
  -- Spring Data groups `A And B Or C` as (A and B) or C.
  local groups = { {} }
  local previous

  for _, part in ipairs(parts.criteria ~= '' and derived.split_criteria(parts.criteria) or {}) do
    local property, operator = derived.split_operator(part.text)
    local path = derived.property(model, ent, property)
    local text, values, err = criterion(path, operator, #labels + 1, joins, joined)

    if not text then
      return nil, err
    end

    for k = 1, values do
      labels[#labels + 1] = (property:sub(1, 1):lower() .. property:sub(2)) .. (values > 1 and (' ' .. k) or '')
    end

    if previous and parts.criteria:sub(previous, part.start - 1) == 'Or' then
      groups[#groups + 1] = {}
    end

    table.insert(groups[#groups], text)
    previous = part.start + #part.text
  end

  local order = {}

  for _, seg in ipairs(parts.order and derived.order_parts(parts.order) or {}) do
    local path = derived.property(model, ent, seg.property)
    order[#order + 1] = expression(path, joins, joined) .. (seg.desc and ' desc' or ' asc')
  end

  local select = checked.subject == 'count' and ('count(%s)'):format(ALIAS) or ALIAS
  local out = {
    ('select %s%s from %s %s'):format(parts.distinct and 'distinct ' or '', select, ent.name, ALIAS),
  }

  vim.list_extend(out, joins)

  if #groups[1] > 0 then
    local ors = vim.tbl_map(function(g)
      return #groups > 1 and #g > 1 and ('(' .. table.concat(g, ' and ') .. ')') or table.concat(g, ' and ')
    end, groups)
    out[#out + 1] = 'where ' .. table.concat(ors, ' or ')
  end

  if #order > 0 then
    out[#out + 1] = 'order by ' .. table.concat(order, ', ')
  end

  return { jpql = table.concat(out, ' '), labels = labels, limit = parts.limit }
end

return M
