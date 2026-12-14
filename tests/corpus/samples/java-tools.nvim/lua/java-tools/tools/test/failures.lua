---@mod java-tools.tools.test.failures jumping between failures
---
---@brief [[
---`]t` and `[t` move to the next and previous failed test of the buffer, going by the marks the last run
---left. `:Java test source` jumps to the code a failure ran into: the innermost frame of its stack trace
---that is in the project's main sources, not the test.
---@brief ]]

local protocol = require('java-tools.tools.test.protocol')
local results = require('java-tools.tools.test.results')
local util = require('java-tools.core.util')

local M = {}

---0-based rows of the failed tests in `buf`, top to bottom.
---@param buf integer
---@return integer[]
function M.rows(buf)
  local uri = vim.uri_from_bufnr(buf)
  local rows = {}

  for key, r in pairs(results.state) do
    local loc = results.locations[key]

    if r.status == 'failed' and loc and loc.uri == uri then
      table.insert(rows, loc.range.start.line)
    end
  end

  table.sort(rows)

  return rows
end

---The row `count` failures away from `row`, or the last one there is in that direction. Nil when there is none.
---@param rows integer[] Sorted.
---@param row integer
---@param dir 1|-1
---@param count integer
---@return integer|nil
function M.step(rows, row, dir, count)
  local found

  for i = dir == 1 and 1 or #rows, dir == 1 and #rows or 1, dir do
    if (rows[i] - row) * dir > 0 then
      found = rows[i]
      count = count - 1

      if count == 0 then
        break
      end
    end
  end

  return found
end

---Moves the cursor to a failed test of the current buffer.
---@param dir 1|-1
function M.jump(dir)
  local rows = M.rows(0)

  if #rows == 0 then
    util.notify('No failed tests in this file')
    return
  end

  local row = M.step(rows, vim.api.nvim_win_get_cursor(0)[1] - 1, dir, vim.v.count1)

  if not row then
    util.notify(dir == 1 and 'No failed tests below' or 'No failed tests above')
    return
  end

  vim.cmd("normal! m'")
  vim.api.nvim_win_set_cursor(0, { row + 1, 0 })
end

---The innermost frame of a failure that is in the main sources and not in the test itself.
---@param r java-tools.test.Result
---@param root string
---@return { file: string, line: integer }|nil
function M.project_frame(r, root)
  for _, f in ipairs(protocol.frames(r.trace)) do
    local in_test = f.class == r.class or vim.startswith(f.class, r.class .. '$')
    local file = not in_test and results.in_sources(f.class, root, { 'main' })

    if file then
      return { file = file, line = f.line }
    end
  end
end

---The failed test whose method the cursor is in, in the current buffer.
---@return java-tools.test.Result|nil
function M.failed_at_cursor()
  local buf = vim.api.nvim_get_current_buf()
  local row = vim.api.nvim_win_get_cursor(0)[1] - 1
  local target = require('java-tools.tools.generate.javadoc').target_at(util.buf_text(buf), row)

  if not target or target.kind == 'type' then
    return nil
  end

  local uri = vim.uri_from_bufnr(buf)

  for key, r in pairs(results.state) do
    local loc = results.locations[key]
    local at = loc and loc.range.start.line

    if r.status == 'failed' and loc.uri == uri and at >= target.first and at <= target.last then
      return r
    end
  end
end

---The last failed test of the last run.
---@return java-tools.test.Result|nil, string|nil root
local function last_failed()
  local last = require('java-tools.tools.test.runner').last
  local failed

  for _, r in ipairs(last and last.parser and last.parser:tests() or {}) do
    if r.status == 'failed' then
      failed = r
    end
  end

  return failed, last and last.root
end

---Opens the code a failure ran into: the one of the failed test under the cursor, else the last one.
function M.jump_to_source()
  local failed = M.failed_at_cursor()
  local root

  if not failed then
    failed, root = last_failed()
  end

  root = root or require('java-tools.core.project').root_of(0)

  if not failed then
    util.notify('No failed test to follow')
    return
  end

  local frame = M.project_frame(failed, root)

  if not frame then
    util.notify('The failure never left the test')
    return
  end

  vim.cmd.edit(vim.fn.fnameescape(frame.file))
  pcall(vim.api.nvim_win_set_cursor, 0, { frame.line, 0 })
end

return M
