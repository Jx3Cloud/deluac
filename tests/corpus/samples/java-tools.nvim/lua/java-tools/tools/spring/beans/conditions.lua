---@mod java-tools.tools.spring.beans.conditions when a bean exists
---
---@brief [[
---Beans that only exist under some profiles or property values. Two beans of a type
---clash only when both can be active at once, and a bean that only some profiles
---define leaves the others unable to start.
---
---Read from the annotations:
---
---  @Profile("dev"), @Profile({"a", "b"}), @Profile("!prod & cloud")
---    on the bean, or on the @Configuration class of a @Bean method
---  @ConditionalOnProperty(name = "x", havingValue = "y", matchIfMissing = true)
---  @ConditionalOnMissingBean, which backs off when another candidate exists
---
---Every other @Conditional* can't be decided from source, so findings that depend on
---one are only warnings.
---@brief ]]

local scanner = require('java-tools.java.scanner')

local M = {}

---@class java-tools.spring.Conditions
---@field profiles? string[] Profile expressions, any of which activates the bean.
---@field props { name: string, value?: string, if_missing: boolean }[]
---@field backs_off boolean @ConditionalOnMissingBean.
---@field unknown boolean Another @Conditional* that source can't decide.

---Values of an annotation attribute as strings, or nil.
---@param ann java-tools.java.Annotation
---@param ... string attribute names to try
---@return string[]|nil
local function strings(ann, ...)
  for _, key in ipairs { ... } do
    local list = scanner.arg_strings(ann, key)

    if list and #list > 0 then
      return list
    end
  end
end

---The conditions on a bean. `outer` are the annotations of the configuration class
---that declares a @Bean method.
---@param anns java-tools.java.Annotation[]
---@param outer? java-tools.java.Annotation[]
---@return java-tools.spring.Conditions
function M.of(anns, outer)
  local c = { props = {}, backs_off = false, unknown = false }

  for _, list in ipairs { outer or {}, anns } do
    for _, a in ipairs(list) do
      if a.name == 'Profile' then
        local exprs = strings(a, 'value') or {}

        -- A class profile and a method profile must both hold.
        if c.profiles then
          local both = {}

          for _, x in ipairs(c.profiles) do
            for _, y in ipairs(exprs) do
              table.insert(both, ('(%s) & (%s)'):format(x, y))
            end
          end

          exprs = both
        end

        c.profiles = exprs
      elseif a.name == 'ConditionalOnProperty' then
        local prefix = scanner.arg_string(a, 'prefix')
        local value = scanner.arg_string(a, 'havingValue')
        local if_missing = scanner.arg_text(a, 'matchIfMissing') == 'true'

        for _, name in ipairs(strings(a, 'name', 'value') or {}) do
          table.insert(c.props, {
            name = prefix and (prefix .. '.' .. name) or name,
            value = value ~= '' and value or nil,
            if_missing = if_missing,
          })
        end
      elseif a.name == 'ConditionalOnMissingBean' then
        c.backs_off = true
      elseif a.name:match('^Conditional') then
        c.unknown = true
      end
    end
  end

  return c
end

---Whether a profile expression holds for a set of active profiles.
---Grammar: names, `!`, `&`, `|` and parentheses.
---@param expr string
---@param active table<string, boolean>
---@return boolean
function M.profile_holds(expr, active)
  local toks = {}

  for tok in expr:gmatch('%s*([!&|()]?[^!&|()%s]*)') do
    if tok ~= '' then
      local op, rest = tok:match('^([!&|()])(.*)$')

      if op then
        table.insert(toks, op)

        if rest ~= '' then
          table.insert(toks, rest)
        end
      else
        table.insert(toks, tok)
      end
    end
  end

  local i = 1
  local parse_or

  local function parse_unary()
    local t = toks[i]
    i = i + 1

    if t == '!' then
      return not parse_unary()
    elseif t == '(' then
      local v = parse_or()
      i = i + 1
      return v
    end

    return active[t] == true
  end

  local function parse_and()
    local v = parse_unary()

    while toks[i] == '&' do
      i = i + 1
      v = parse_unary() and v
    end

    return v
  end

  parse_or = function()
    local v = parse_and()

    while toks[i] == '|' do
      i = i + 1
      v = parse_and() or v
    end

    return v
  end

  return parse_or()
end

---Profile names an expression mentions.
---@param expr string
---@param into table<string, boolean>
local function names_in(expr, into)
  for name in expr:gmatch('[^!&|()%s]+') do
    into[name] = true
  end
end

---@class java-tools.spring.Scenario
---@field profiles table<string, boolean> Active profiles, `default` when none is set.
---@field props table<string, string|false> A value per property, or false when unset.
---@field plain? boolean No profile or property is involved at all.

---Every combination of the profiles and property values these conditions mention,
---so callers can ask which beans exist in each. Capped, since only a few names ever
---matter to one injection point.
---@param list java-tools.spring.Conditions[]
---@return java-tools.spring.Scenario[]
function M.scenarios(list)
  local names, values = {}, {}

  for _, c in ipairs(list) do
    for _, expr in ipairs(c.profiles or {}) do
      names_in(expr, names)
    end

    for _, p in ipairs(c.props) do
      values[p.name] = values[p.name] or { [false] = true }
      values[p.name][p.value or 'true'] = true
    end
  end

  names.default = nil
  local profile_list = vim.tbl_keys(names)
  table.sort(profile_list)

  while #profile_list > 6 do
    table.remove(profile_list)
  end

  local out = {}

  for mask = 0, 2 ^ #profile_list - 1 do
    local active = {}

    for b, name in ipairs(profile_list) do
      if math.floor(mask / 2 ^ (b - 1)) % 2 == 1 then
        active[name] = true
      end
    end

    if next(active) == nil then
      active.default = true
    end

    table.insert(out, { profiles = active, props = {}, plain = #profile_list == 0 and next(values) == nil })
  end

  for name, set in pairs(values) do
    local grown = {}

    for _, s in ipairs(out) do
      for value in pairs(set) do
        local copy = { profiles = s.profiles, props = vim.deepcopy(s.props) }
        copy.props[name] = value
        table.insert(grown, copy)
      end
    end

    out = grown

    if #out > 256 then
      break
    end
  end

  return out
end

---Whether a bean with these conditions exists in a scenario, before backing off.
---@param c java-tools.spring.Conditions
---@param s java-tools.spring.Scenario
---@return boolean
function M.active(c, s)
  if c.profiles then
    local any = false

    for _, expr in ipairs(c.profiles) do
      if M.profile_holds(expr, s.profiles) then
        any = true
        break
      end
    end

    if not any then
      return false
    end
  end

  for _, p in ipairs(c.props) do
    local v = s.props[p.name]

    if v == nil or v == false then
      if not p.if_missing then
        return false
      end
    elseif p.value and v ~= p.value then
      return false
    elseif not p.value and v == 'false' then
      return false
    end
  end

  return true
end

---Whether conditions limit a bean at all.
---@param c java-tools.spring.Conditions
---@return boolean
function M.limited(c)
  return c.profiles ~= nil or #c.props > 0 or c.backs_off or c.unknown
end

---How a scenario reads in a message: `with profile dev` or `with app.cache=redis`.
---Empty when nothing depends on profiles or properties.
---@param s java-tools.spring.Scenario
---@return string
function M.describe(s)
  if s.plain then
    return ''
  end

  local parts = {}
  local profiles = vim.tbl_keys(s.profiles)
  table.sort(profiles)

  if not (#profiles == 1 and profiles[1] == 'default') then
    table.insert(parts, (#profiles == 1 and 'profile ' or 'profiles ') .. table.concat(profiles, ', '))
  end

  local props = vim.tbl_keys(s.props)
  table.sort(props)

  for _, name in ipairs(props) do
    local v = s.props[name]
    table.insert(parts, v and (name .. '=' .. v) or (name .. ' unset'))
  end

  return #parts > 0 and ('with ' .. table.concat(parts, ' and ')) or 'with no profile active'
end

return M
