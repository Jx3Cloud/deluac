---@mod java-tools.tools.refactor.impl.support shared steps of the refactorings
---
---@brief [[
---Builds the code action params of the cursor or a selection, asks jdtls for a refactoring
---edit, applies what it returns and picks between the choices it offers.
---@brief ]]

local async = require('java-tools.core.async')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

function M.client_of(buf)
  return require('java-tools.core.jdtls').client(buf)
end

function M.format_opts(buf)
  return {
    tabSize = vim.lsp.util.get_effective_tabstop(buf),
    insertSpaces = vim.bo[buf].expandtab,
  }
end

---Code action params for the cursor or a line range.
---@param buf integer
---@param opts? { range: integer, line1: integer, line2: integer }
---@return table
function M.params(buf, opts)
  local params

  if opts and opts.range == 2 then
    -- A visual selection: use the exact marks when they belong to these lines.
    local s, e = vim.api.nvim_buf_get_mark(buf, '<'), vim.api.nvim_buf_get_mark(buf, '>')

    if s[1] == opts.line1 and e[1] == opts.line2 then
      local last = vim.api.nvim_buf_get_lines(buf, e[1] - 1, e[1], false)[1] or ''
      local ecol = math.min(e[2] + 1, #last)
      params = vim.lsp.util.make_given_range_params({ s[1], s[2] }, { e[1], ecol }, buf, 'utf-16')
      -- make_given_range_params counts the end column inclusively; send the exclusive end.
      params.range['end'] = util.to_lsp(last, e[1] - 1, ecol, 'utf-16')
    else
      local last = vim.api.nvim_buf_get_lines(buf, opts.line2 - 1, opts.line2, false)[1] or ''
      params = {
        textDocument = { uri = vim.uri_from_bufnr(buf) },
        range = {
          start = { line = opts.line1 - 1, character = 0 },
          ['end'] = util.to_lsp(last, opts.line2 - 1, #last, 'utf-16'),
        },
      }
    end
  else
    params = vim.lsp.util.make_range_params(0, 'utf-16')
  end

  params.context = { diagnostics = {}, triggerKind = 1 }

  return params
end

function M.is_empty(range)
  return range.start.line == range['end'].line and range.start.character == range['end'].character
end

---Applies what java/getRefactorEdit or java/move returns, then runs its follow-up command.
---@param client vim.lsp.Client
---@param result table|nil
---@param buf integer
---@param name? string Use this name when jdtls asks for a rename afterwards.
function M.apply_result(client, result, buf, name)
  if not result then
    return
  end

  if result.errorMessage and not result.edit then
    util.error(result.errorMessage)
    return
  end

  if result.edit then
    vim.lsp.util.apply_workspace_edit(result.edit, 'utf-16')
  end

  if result.command then
    client:exec_cmd(result.command, { bufnr = buf, rename_to = name })
  elseif name then
    vim.lsp.buf.rename(name, { name = 'jdtls' })
  end
end

---Sends java/getRefactorEdit, asking before refactorings jdtls flags as risky.
---@param client vim.lsp.Client
---@param params table
---@param buf integer
---@param name? string
function M.refactor_edit(client, params, buf, name)
  local err, result = async.request(client, 'java/getRefactorEdit', params, buf)

  if err then
    util.error('Refactoring failed: ' .. (err.message or vim.inspect(err)))
    return
  end

  if result and result.confirmationToken then
    if not ui.confirm('This may change behavior: ' .. (result.errorMessage or '') .. '. Continue?') then
      return
    end

    params.confirmationToken = result.confirmationToken
    err, result = async.request(client, 'java/getRefactorEdit', params, buf)

    if err then
      util.error('Refactoring failed: ' .. (err.message or vim.inspect(err)))
      return
    end
  end

  if not result then
    util.warn(('Cannot %s here'):format(params.command:gsub('(%u)', ' %1'):lower()))
    return
  end

  M.apply_result(client, result, buf, name)
end

---Asks jdtls which expressions the cursor could mean and picks one.
---@return table|nil selection
function M.infer(client, command, params, buf)
  local err, choices = async.request(client, 'java/inferSelection', { command = command, context = params }, buf)

  if err or not choices or #choices == 0 then
    util.warn('Nothing here to ' .. command:gsub('(%u)', ' %1'):lower())
    return nil
  end

  return ui.pick_one(choices, 'Which expression', function(c)
    return c.name
  end, true)
end

---@param scopes string[]|nil
function M.pick_scope(scopes)
  if not scopes or #scopes == 0 then
    return nil, true
  end

  local s = ui.pick_one(scopes, 'Initialize the field in', nil, true)

  return s, s ~= nil
end

return M
