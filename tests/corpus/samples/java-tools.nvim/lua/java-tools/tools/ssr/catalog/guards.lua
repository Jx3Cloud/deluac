---@mod java-tools.tools.ssr.catalog.guards what keeps a fix safe
---
---@brief [[
---The regexes and filters the catalog entries share. A fix only fires on code it can prove
---is the same after the rewrite: names and literals instead of calls, an expression where
---a value is expected, a statement where a statement is, and no lambda that would capture
---a variable that changes or hide a checked exception.
---@brief ]]

local M = {}

---A name, a dotted name or a literal. Evaluating it twice or once gives the same thing.
M.PURE = [[^\(\h\w*\(\.\h\w*\)*\|-\?\d[0-9_.]*[LlFfDd]\?\|"[^"\\]*"\|'[^'\\]'\)$]]

---A name, a literal or a constant like `Integer.MAX_VALUE`. It can't throw when evaluated early.
M.EAGER = [[^\(\(this\.\)\?\h\w*\|\u\w*\.[A-Z][A-Z0-9_]*\|-\?\d[0-9_.]*[LlFfDd]\?\|"[^"\\]*"\|'[^'\\]'\)$]]

---Something that changes a variable or builds a lambda around one.
M.CHANGES = [[++\|--\|=\|->\|::]]

---A chain of names, calls and indexes that needs no parentheses after a `!`.
M.CHAIN = [=[^\(\w\|\.\|\[[^]]*\]\|([^()]*)\)\+$]=]

---The same, with a `!` in front, which already is a negation.
M.NEGATED_CHAIN = [=[^!\?\(\w\|\.\|\[[^]]*\]\|([^()]*)\)\+$]=]

M.STRING = [[^\(java\.lang\.\)\?String$]]
M.BYTES = [[^byte\[\]$]]
M.BOOLEAN = '^boolean$'
M.FILE_OR_NAME = [[^\(\(java\.io\.\)\?File\|\(java\.lang\.\)\?String\)$]]
M.ITERATOR = [[^\(java\.util\.\)\?Iterator\(<.*>\)\?$]]

M.OPTIONAL = [[^\(java\.util\.\)\?Optional\(<.*>\)\?$]]

local MAPS =
  [[\(java\.util\.\(concurrent\.\)\?\)\?\(\(Hash\|LinkedHash\|Tree\|ConcurrentHash\|Sorted\|Navigable\)\?Map\)]]

---Type regex of a map, with `value` as its value type when given.
---@param value? string like `Integer`
---@return string
function M.map_type(value)
  if value then
    return '^' .. MAPS .. [[<.*,\s*\(java\.lang\.\)\?]] .. value .. '>$'
  end

  return '^' .. MAPS .. [[\(<.*>\)\?$]]
end

M.COLLECTION = [[^\(java\.util\.\)\?\(\(Array\|Linked\|Hash\|LinkedHash\|Tree\)\?\(List\|Set\)\|Collection]]
  .. [[\|\(Array\)\?Deque\|Queue\|PriorityQueue\|SortedSet\|NavigableSet\)\(<.*>\)\?$]]

local VALUE_BEFORE = { ['='] = true, ['('] = true, [','] = true, ['return'] = true, ['->'] = true }
local VALUE_AFTER = { [';'] = true, [')'] = true, [','] = true, [']'] = true, ['}'] = true }
local STATEMENT_BEFORE = { ['{'] = true, ['}'] = true, [';'] = true }
local BODY_BEFORE = { ['{'] = true, ['}'] = true, [';'] = true, [')'] = true, ['else'] = true }

local function escape(s)
  return (s:gsub('%W', '%%%0'))
end

---How often `name` appears as a whole word in `text`.
---@param text string
---@param name string
---@return integer
function M.count(text, name)
  local _, n = text:gsub('%f[%w_]' .. escape(name) .. '%f[^%w_]', '')

  return n
end

---The match is a whole value, like the sides of a ternary the rewrite replaces. Without
---this, `a && x ? y : z` would lose its `a &&`.
---@param m table
---@return boolean
function M.is_value(m)
  return VALUE_BEFORE[m.prev] == true and VALUE_AFTER[m.next] == true
end

---The match starts a statement of its own.
---@param m table
---@return boolean
function M.starts_statement(m)
  return STATEMENT_BEFORE[m.prev] == true
end

---The match is a statement, alone or as the body of an if, a loop or an else. A value that
---is used, like `x = m.put(...)`, is not.
---@param m table
---@return boolean
function M.is_statement(m)
  return BODY_BEFORE[m.prev] == true
end

---A statement a rewrite may move into a lambda: no checked exception can come out of it.
---Any `try` or `throws` around the match counts as one, since the types are not known here.
---@param m table
---@return boolean
function M.no_checked(m)
  return M.count(m.method, 'throws') == 0 and M.count(m.method, 'try') == 0
end

---No name in `text` changes more than once in the method, so a lambda can capture it.
---@param m table
---@param text string
---@return boolean
function M.capturable(m, text)
  for name in text:gmatch('[%a_][%w_]*') do
    local p = '%f[%w_]' .. name .. '%f[^%w_]'
    local _, steps = m.method:gsub('%+%+' .. p, '')
    local _, after = m.method:gsub(p .. '%s*%+%+', '')
    local _, less = m.method:gsub('%-%-' .. p, '')
    local _, below = m.method:gsub(p .. '%s*%-%-', '')
    local _, sets = m.method:gsub(p .. '%s*[%+%-%*/%%&|%^]?=[^=]', '')

    if steps + after + less + below > 0 or sets > 1 then
      return false
    end
  end

  return true
end

---A lambda over `text` is safe here: it throws no checked exception and captures only
---what stays the same.
---@param m table
---@param text string
---@return boolean
function M.lambda_ok(m, text)
  return M.no_checked(m) and M.capturable(m, text)
end

return M
