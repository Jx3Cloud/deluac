---@mod java-tools.tools.analysis.errorprone Error Prone findings from compiler output
---
---@brief [[
---Error Prone runs inside javac and writes no report, so its findings are read from the
---compiler output. Maven prints `[WARNING] File.java:[18,17] [Check] message` and Gradle
---prints javac's `File.java:18: warning: [Check] message` with a caret line under the
---code. Both are followed by a `(see url)` line and sometimes a suggested fix.
---
---Error Prone checks are named in CamelCase. javac's own lint warnings, like
---`[deprecation]`, use lower case and are left out.
---@brief ]]

local rules = require('java-tools.tools.analysis.rules')

local M = {}

---@param line string
---@return { level: string, path: string, row: integer, col: integer|nil, code: string, message: string }|nil
local function header(line)
  local level, path, row, col, code, message =
    line:match('^%[(%u+)%]%s+(.-%.java):%[(%d+),(%d+)%]%s+%[(%u[%w]*)%]%s+(.*)$')

  if not level then
    path, row, level, code, message = line:match('^(.-%.java):(%d+):%s+(%a+):%s+%[(%u[%w]*)%]%s+(.*)$')
  end

  if not level then
    return nil
  end

  return {
    level = level,
    path = path,
    row = tonumber(row) - 1,
    col = col and tonumber(col) - 1,
    code = code,
    message = message,
  }
end

---Finds the column of a javac caret line, the line that holds only spaces and a `^`.
---@param line string|nil
---@return integer|nil
local function caret(line)
  local before = line and line:match('^(%s*)%^%s*$')

  return before and #before
end

---@param output string stdout and stderr of the build
---@return java-tools.analysis.Finding[]
function M.parse(output)
  local lines = vim.split(output:gsub('\27%[[%d;]*m', ''), '\n', { plain = true })
  local out = {}
  local current

  for i, line in ipairs(lines) do
    local h = header(line)

    if h then
      current = {
        tool = 'errorprone',
        path = h.path,
        row = h.row,
        col = h.col or caret(lines[i + 2]) or 0,
        severity = rules.errorprone(h.level),
        code = h.code,
        message = h.message,
        url = rules.errorprone_url(h.code),
      }
      table.insert(out, current)
    elseif current then
      local url = line:match('^%s+%(see (https?://[^%)%s]+)%)')
      local fix = line:match('^%s+(Did you mean .+)$')

      if url then
        current.url = url
      elseif fix then
        current.message = current.message .. ' ' .. fix
      end
    end
  end

  return out
end

return M
