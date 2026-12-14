---@mod java-tools.util.text text and names
---
---@brief [[
---Splits text into lines, converts between snake, camel and Pascal case, makes plurals,
---and escapes Lua patterns.
---@brief ]]

local M = {}

---Byte offset in `text` to a 0-based row and column.
---@param text string
---@param offset integer 1-based byte offset
---@return integer row, integer col
function M.offset_to_pos(text, offset)
  local row = 0
  local line_start = 1
  local i = 1

  while true do
    local nl = text:find('\n', i, true)

    if not nl or nl >= offset then
      break
    end

    row = row + 1
    line_start = nl + 1
    i = nl + 1
  end

  return row, offset - line_start
end

---Lines of `text`, split on newlines.
---@param text string
---@return string[]
function M.lines(text)
  return vim.split(text, '\n', { plain = true })
end

---Snake case of a Java name the way Hibernate's default naming strategy writes it.
---`orderLine` gives `order_line` and `URLKey` gives `url_key`.
---@param name string
---@return string
function M.snake(name)
  local s = name:gsub('(%l)(%u)', '%1_%2'):gsub('(%u)(%u%l)', '%1_%2'):gsub('(%d)(%a)', '%1_%2')
  return s:lower()
end

local IRREGULAR = { person = 'people', child = 'children', man = 'men', woman = 'women', index = 'indexes' }

---English plural of a word, for table and collection names.
---`book` gives `books`, `category` gives `categories`, `address` gives `addresses`.
---@param s string
---@return string
function M.plural(s)
  local lower = s:lower()

  for word, plural in pairs(IRREGULAR) do
    if lower == word or lower:match('_' .. word .. '$') then
      return s:sub(1, #s - #word) .. plural
    end
  end

  if s:match('[^aeiouAEIOU][yY]$') then
    return s:sub(1, -2) .. 'ies'
  end

  if s:match('[sxzSXZ]$') or s:match('[cCsS][hH]$') then
    return s .. 'es'
  end

  return s .. 's'
end

---`order_line` gives `orderLine`.
---@param name string
---@return string
function M.camel(name)
  local s = name:lower():gsub('_(%w)', function(c)
    return c:upper()
  end)
  return s
end

---`order_line` gives `OrderLine`.
---@param name string
---@return string
function M.pascal(name)
  local c = M.camel(name)
  return c:sub(1, 1):upper() .. c:sub(2)
end

---@param s string
---@return string
function M.lower_first(s)
  return s:sub(1, 1):lower() .. s:sub(2)
end

---@param s string
---@return string
function M.upper_first(s)
  return s:sub(1, 1):upper() .. s:sub(2)
end

---Escapes a string for a Lua pattern.
---@param s string
---@return string
function M.pesc(s)
  return (s:gsub('[%^%$%(%)%%%.%[%]%*%+%-%?]', '%%%0'))
end

return M
