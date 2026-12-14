---@mod java-tools.tools.spring.http.format request text in kulala.nvim's format
---
---@brief [[
---Builds the text of `.http` requests the way kulala.nvim reads them, and finds or
---replaces one request in a file by its name. Every request is a block that starts with a
---`###` line, then a `# @name` line, the request line, headers, a blank line and the body:
---
--->http
---  ### OrderController#create
---  # @name OrderController_create
---  POST {{host}}/orders
---  Content-Type: application/json
---
---  {
---    "total": 0
---  }
---<
---
---This is the only place that writes request text, so the spring and openapi tools
---produce the same shape.
---@brief ]]

local M = {}

---@class java-tools.http.Request
---@field name string Identifier for `# @name`. Anything but letters, digits and `_` is replaced.
---@field title? string Text after `###`, the name by default.
---@field verb string
---@field url string
---@field headers? string[][] Pairs of header name and value.
---@field body? string[] Lines of the body.

---A name kulala accepts as a request variable: letters, digits and underscores.
---@param text string
---@return string
function M.name(text)
  return (text:gsub('[^%w_]+', '_'):gsub('^_+', ''):gsub('_+$', ''))
end

---The lines of one request.
---@param req java-tools.http.Request
---@return string[]
function M.block(req)
  local name = M.name(req.name)
  local lines = { '### ' .. (req.title or name), '# @name ' .. name, req.verb .. ' ' .. req.url }

  for _, header in ipairs(req.headers or {}) do
    lines[#lines + 1] = header[1] .. ': ' .. header[2]
  end

  if req.body and #req.body > 0 then
    lines[#lines + 1] = ''
    vim.list_extend(lines, req.body)
  end

  return lines
end

---The line index (1-based) where the block of a named request starts, and the one after
---where it ends.
---@param lines string[]
---@param name string
---@return integer|nil first, integer|nil past
local function span(lines, name)
  local mark = '# @name ' .. name

  for i, line in ipairs(lines) do
    if vim.trim(line) == mark then
      local first = i

      -- The block starts at its `###` line, which is the one above the name.
      if i > 1 and lines[i - 1]:match('^###') then
        first = i - 1
      end

      local past = i + 1

      while past <= #lines and not lines[past]:match('^###') do
        past = past + 1
      end

      return first, past
    end
  end
end

---Puts a request into a file's text: replaces the request of the same name, or adds it at
---the end. Requests with other names and anything outside the block stay as they are.
---@param text string|nil The file's text, nil when there is no file yet.
---@param req java-tools.http.Request
---@return string text
function M.upsert(text, req)
  local lines = vim.split(text or '', '\n', { plain = true })

  if lines[#lines] == '' then
    table.remove(lines)
  end

  local block = M.block(req)
  local first, past = span(lines, M.name(req.name))

  if first then
    -- The blank line that separates blocks stays before the next one.
    local gap = past <= #lines and lines[past - 1] == ''
    local out = vim.list_slice(lines, 1, first - 1)
    vim.list_extend(out, block)

    if gap then
      out[#out + 1] = ''
    end

    vim.list_extend(out, lines, past, #lines)
    lines = out
  else
    if #lines > 0 and lines[#lines] ~= '' then
      lines[#lines + 1] = ''
    end

    vim.list_extend(lines, block)
  end

  return table.concat(lines, '\n') .. '\n'
end

---The line number (1-based) of a named request's request line, for placing the cursor.
---@param text string
---@param name string
---@return integer|nil
function M.row_of(text, name)
  local lines = vim.split(text, '\n', { plain = true })
  local first = span(lines, M.name(name))

  if not first then
    return nil
  end

  for i = first, #lines do
    if lines[i]:match('^%u+%s') then
      return i
    end
  end
end

return M
