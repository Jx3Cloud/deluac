---@mod java-tools.java.analysis what is read from a buffer, once per text
---
---@brief [[
---Every completion request and every round of diagnostics wants the tokens, the line
---starts or the scanned declarations of the same buffer. Reading a large file takes tens
---of milliseconds, and an edit changes the text on each keystroke, so nothing can be kept
---from one keystroke to the next. What can be shared is the work inside one text: the
---first provider that asks pays for it, the others reuse it.
---
---`of(buf)` gives a record with the lazy fields `tokens`, `starts` and `scan`. The record
---is replaced when the buffer changes, and dropped when the buffer goes away.
---@brief ]]

local scanner = require('java-tools.java.scanner')

local M = {}

---@class java-tools.java.Analysis
---@field tick integer Changedtick of the buffer when it was read.
---@field text string
---@field tokens java-tools.java.Token[]
---@field starts integer[] Offset of each line's first byte, 1-based.
---@field scan java-tools.java.File
---@field file? java-tools.concurrency.File Rules' view of the text, set by the first rule set that wants it.

local COMPUTE = {
  tokens = function(a)
    return scanner.tokenize(a.text)
  end,
  starts = function(a)
    return scanner.line_starts(a.text)
  end,
  scan = function(a)
    return scanner.scan(a.text, a.tokens, a.starts)
  end,
}

local LAZY = {
  __index = function(a, key)
    local compute = COMPUTE[key]

    if compute then
      local value = compute(a)
      rawset(a, key, value)

      return value
    end
  end,
}

local cache = require('java-tools.core.server.buffers').track {} ---@type table<integer, java-tools.java.Analysis>

---The analysis of a buffer's text. Pass `text` and its `tick` when the caller already
---has them, which keeps an old request on the text it started with.
---@param buf integer
---@param text? string
---@param at? integer
---@return java-tools.java.Analysis
function M.of(buf, text, at)
  local tick = at or vim.api.nvim_buf_get_changedtick(buf)
  local hit = cache[buf]

  if hit and hit.tick == tick then
    return hit
  end

  hit = setmetatable(
    { tick = tick, text = text or table.concat(vim.api.nvim_buf_get_lines(buf, 0, -1, false), '\n') },
    LAZY
  )
  cache[buf] = hit

  return hit
end

return M
