---@mod java-tools.tools.generate.prompts.support shared helpers of the prompts
---
---@brief [[
---Finds the code action params and client of a prompt command, applies the edit jdtls
---sends back with blank lines between the new members, and reports errors.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---The code action params a prompt command works on.
---@param cmd lsp.Command
---@param ctx table
---@return table params, integer buf, vim.lsp.Client|nil client
function M.context(cmd, ctx)
  local params = cmd.arguments and cmd.arguments[1]

  if type(params) ~= 'table' or not params.textDocument then
    params = ctx.params
  end

  local buf = ctx.bufnr or vim.api.nvim_get_current_buf()
  local client = ctx.client_id and vim.lsp.get_client_by_id(ctx.client_id)
    or require('java-tools.core.jdtls').client(buf)

  return params, buf, client
end

---Rows that need a blank line after them, between members in
---`lines[first..last]`. jdtls inserts generated members back to back. Pure.
---@param lines string[]
---@param first integer 1-based
---@param last integer 1-based, inclusive
---@return integer[] rows 1-based; a blank line goes after each
function M.blank_rows(lines, first, last)
  local rows = {}

  local function indent(l)
    return #(l:match('^%s*'))
  end

  for i = math.max(first - 1, 1), math.min(last, #lines - 1) do
    local line, nxt = lines[i], lines[i + 1]

    if line:match('%S') and nxt:match('%S') and indent(line) == indent(nxt) and not nxt:match('^%s*}') then
      local closes = line:match('^%s*}%s*$') ~= nil
      local field_then_member = line:match(';%s*$') ~= nil
        and (nxt:match('^%s*@') ~= nil or nxt:match('%)%s*[%w%s,.<>]*{%s*$') ~= nil)

      if closes or field_then_member then
        table.insert(rows, i)
      end
    end
  end

  return rows
end

---Applies a generate edit, then spaces the members it added.
---@param edit lsp.WorkspaceEdit|nil
function M.apply(edit)
  if not edit then
    return
  end

  -- Where each edit lands in a loaded buffer, to space only what was generated.
  local spans = {}

  for uri, edits in pairs(edit.changes or {}) do
    local b = vim.uri_to_bufnr(uri)

    for _, e in ipairs(edits) do
      local _, n = e.newText:gsub('\n', '')
      table.insert(spans, { buf = b, first = e.range.start.line + 1, last = e.range.start.line + 1 + n })
    end
  end

  vim.lsp.util.apply_workspace_edit(edit, 'utf-16')

  table.sort(spans, function(a, b)
    return a.first > b.first
  end)

  for _, s in ipairs(spans) do
    if vim.api.nvim_buf_is_loaded(s.buf) then
      local lines = vim.api.nvim_buf_get_lines(s.buf, 0, -1, false)
      local rows = M.blank_rows(lines, s.first, s.last)

      for i = #rows, 1, -1 do
        vim.api.nvim_buf_set_lines(s.buf, rows[i], rows[i], false, { '' })
      end
    end
  end
end

function M.report(what, err)
  util.error(what .. ': ' .. (err.message or vim.inspect(err)))
end

function M.field_label(f)
  return ('%s: %s'):format(f.name, f.type)
end

return M
