---@mod java-tools.tools.database.props.properties Properties files
---
---@brief [[
---Parses `.properties` text into a flat table of keys and values.
---@brief ]]

local M = {}

---Unescapes a .properties value or key.
---@param s string
---@return string
local function unescape(s)
  return (
    s:gsub('\\u(%x%x%x%x)', function(h)
      return vim.fn.nr2char(tonumber(h, 16))
    end)
      :gsub('\\(.)', { t = '\t', n = '\n', r = '\r', f = '\f' })
      :gsub('\\(.)', '%1')
  )
end

---Parses .properties text into a flat table.
---@param text string
---@return table<string, string>
function M.parse_properties(text)
  local out = {}
  local lines = vim.split(text, '\r?\n')
  local i = 1

  while i <= #lines do
    local line = lines[i]:gsub('^%s+', '')
    i = i + 1

    if line ~= '' and not line:match('^[#!]') then
      -- A line ending in an odd number of backslashes continues on the next one.
      while line:match('\\+$') and #line:match('\\+$') % 2 == 1 and i <= #lines do
        line = line:sub(1, -2) .. lines[i]:gsub('^%s+', '')
        i = i + 1
      end

      local key, value
      local j = 1
      local esc = false

      while j <= #line do
        local c = line:sub(j, j)

        if esc then
          esc = false
        elseif c == '\\' then
          esc = true
        elseif c == '=' or c == ':' or c:match('%s') then
          break
        end

        j = j + 1
      end

      key = line:sub(1, j - 1)
      value = line:sub(j):gsub('^%s*[=:]?%s*', '', 1)
      out[unescape(key)] = unescape(value)
    end
  end

  return out
end

return M
