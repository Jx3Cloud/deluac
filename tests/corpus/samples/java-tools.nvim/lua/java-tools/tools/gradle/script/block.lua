---@mod java-tools.tools.gradle.script.block blocks of a build script
---
---@brief [[
---Finds the rows of a `name { }` block in a Groovy or Kotlin build script.
---@brief ]]

local M = {}

---Row range of the block `name { }` among rows `from` to `to`, at the nesting of `from`.
---@param lines string[]
---@param name string
---@param from? integer 1-based
---@param to? integer
---@return integer|nil open_row, integer|nil close_row 0-based
function M.block(lines, name, from, to)
  local depth = 0
  local open

  for i = from or 1, to or #lines do
    local code = lines[i]:gsub('//.*$', '')

    if not open and depth == 0 and code:match('^%s*' .. name .. '%s*{') then
      open = i - 1
    end

    for c in code:gmatch('[{}]') do
      depth = depth + (c == '{' and 1 or -1)

      if open and depth == 0 then
        return open, i - 1
      end
    end
  end
end

return M
