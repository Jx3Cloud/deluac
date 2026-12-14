---@mod java-tools.tools.templates.context where the cursor is in Java code
---
---@brief [[
---Tells a method body from a class body from the top of a file, and notices when
---the cursor sits in a string or a comment, so templates only show where they fit.
---
---One pass over the text before the cursor, jumping from one brace, quote or
---comment to the next with `string.find`, so a long file still costs a few ms.
---@brief ]]

local M = {}

---@alias java-tools.templates.Where 'statement'|'class'|'top'|'none'

---Whether the code before an opening brace starts a class body: a type declaration
---or an anonymous class, as opposed to a method, a block or an array initializer.
---@param head string text between the previous `;`, `{` or `}` and the brace
---@return 'class'|'block'
local function kind_of(head)
  head = head:gsub('@[%w_.]+%b()', ''):gsub('%s+', ' ')

  for _, word in ipairs { 'class', 'interface', 'enum', 'record' } do
    if head:find('%f[%w_]' .. word .. '%f[^%w_]') then
      return 'class'
    end
  end

  if head:find('new%s+[%w_.]+%s*%b<>?%s*%b()%s*$') or head:find('new%s+[%w_.]+%s*%b()%s*$') then
    return 'class'
  end

  return 'block'
end

---Where the string literal opening at `s` ends: the position after its closing quote.
---Handles escapes and text blocks. Nil when it doesn't close.
---@param text string
---@param s integer
---@return integer|nil
local function string_end(text, s)
  if text:sub(s, s + 2) == '"""' then
    local close = text:find('"""', s + 3, true)
    return close and close + 3
  end

  local i = s + 1

  while true do
    local c = text:find('["\\\n]', i)

    if not c or text:sub(c, c) == '\n' then
      return nil
    elseif text:sub(c, c) == '\\' then
      i = c + 2
    else
      return c + 1
    end
  end
end

---Where `offset` (1-based, exclusive) falls in `text`.
---@param text string
---@param offset integer
---@return java-tools.templates.Where
function M.where(text, offset)
  local stack = {}
  local i = 1
  local segment_start = 1
  local limit = offset - 1

  while i <= limit do
    local s = text:find('[{}"\'/;]', i)

    if not s or s > limit then
      break
    end

    local c = text:sub(s, s)

    if c == '"' then
      local after = string_end(text, s)

      if not after or after > limit + 1 then
        return 'none'
      end

      i = after
    elseif c == "'" then
      local close = text:find("[^\\]'", s + 1) or text:find("'", s + 1, true)

      if not close or close + 1 > limit then
        return 'none'
      end

      i = close + 2
    elseif c == '/' and text:sub(s + 1, s + 1) == '/' then
      local nl = text:find('\n', s, true)

      if not nl or nl > limit then
        return 'none'
      end

      i = nl + 1
    elseif c == '/' and text:sub(s + 1, s + 1) == '*' then
      local close = text:find('*/', s + 2, true)

      if not close or close + 1 > limit then
        return 'none'
      end

      i = close + 2
    elseif c == '{' then
      table.insert(stack, kind_of(text:sub(segment_start, s - 1)))
      segment_start = s + 1
      i = s + 1
    elseif c == '}' then
      table.remove(stack)
      segment_start = s + 1
      i = s + 1
    else
      if c == ';' then
        segment_start = s + 1
      end

      i = s + 1
    end
  end

  local top = stack[#stack]

  if not top then
    return 'top'
  end

  return top == 'class' and 'class' or 'statement'
end

---A variable in scope at the cursor, found by reading upward from it.
---@class java-tools.templates.Variable
---@field name string
---@field type string
---@field row integer 0-based

local PRIMITIVES = {
  int = true,
  long = true,
  short = true,
  byte = true,
  char = true,
  boolean = true,
  float = true,
  double = true,
}

local KEYWORDS = {
  ['return'] = true,
  ['new'] = true,
  ['throw'] = true,
  ['else'] = true,
  ['case'] = true,
  ['package'] = true,
  ['import'] = true,
}

---Variables declared above the cursor in the enclosing method, nearest first.
---Locals, for-each variables and the method's parameters.
---@param lines string[]
---@param row integer 0-based cursor row
---@return java-tools.templates.Variable[]
function M.variables(lines, row)
  local found = {}
  local seen = {}

  local function add(type_text, name, r)
    type_text = vim.trim(type_text):gsub('^final%s+', '')

    if seen[name] or KEYWORDS[type_text] or KEYWORDS[name] or type_text == '' then
      return
    end

    seen[name] = true
    table.insert(found, { name = name, type = type_text, row = r })
  end

  -- 200 lines covers any method a person reads; the scan stops at its signature.
  for r = row, math.max(0, row - 200), -1 do
    local line = lines[r + 1] or ''

    for type_text, name in line:gmatch('for%s*%(%s*([%w_.<>%[%]?, ]-)%s+([%a_][%w_]*)%s*:') do
      add(type_text, name, r)
    end

    local decl_type, decl_name = line:match('^%s*([%w_.<>%[%]?, ]-[%w_>%]])%s+([%a_][%w_]*)%s*=[^=]')

    if not decl_type then
      decl_type, decl_name = line:match('^%s*([%w_.<>%[%]?, ]-[%w_>%]])%s+([%a_][%w_]*)%s*;')
    end

    if decl_type and not decl_type:find('^return') then
      add(decl_type, decl_name, r)
    end

    -- A method signature ends the search, after taking its parameters.
    local params = line:match('^%s*[%w_.<>%[%]@ ,]-[%w_>%]]%s+[%a_][%w_]*%s*%((.*)%)%s*[%w_.,%s]*{?%s*$')

    if params and not line:find('^%s*[%w_]+%s*%(') and not line:find('=') then
      local param = '%s*[@%w_.%(%)" ]-([%w_.<>%[%]?]+[%w_>%]%.]*)%s+([%a_][%w_]*)%s*,'

      for type_text, name in (params .. ','):gmatch(param) do
        add(type_text, name, r)
      end

      break
    end
  end

  return found
end

---Whether a type can be iterated with for-each.
---@param type_text string
---@return boolean
function M.iterable(type_text)
  if type_text:find('%[%]$') then
    return true
  end

  local base = type_text:match('^([%w_.]+)') or ''
  base = base:match('([%w_]+)$') or base

  return base:find('List$') ~= nil
    or base:find('Set$') ~= nil
    or base:find('Collection$') ~= nil
    or base:find('Iterable$') ~= nil
    or base:find('Queue$') ~= nil
    or base:find('Deque$') ~= nil
end

---Whether a type can hold null.
---@param type_text string
---@return boolean
function M.nullable(type_text)
  return not PRIMITIVES[type_text]
end

return M
