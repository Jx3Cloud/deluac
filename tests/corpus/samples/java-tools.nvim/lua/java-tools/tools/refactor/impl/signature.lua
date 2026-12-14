---@mod java-tools.tools.refactor.impl.signature change signature
---
---@brief [[
---Shows the signature of a method in an editable float and applies the change when the
---user leaves it, and reads that text back into the arguments jdtls expects.
---@brief ]]

local async = require('java-tools.core.async')
local support = require('java-tools.tools.refactor.impl.support')
local util = require('java-tools.core.util')

local M = {}

---Change signature in an editable float. Leaving it (`:w`, `q` or closing) applies the change.
function M.change_signature(client, buf, params, info)
  local cmd_name = 'changeSignature'
  local sig = info

  if not sig or not sig.methodIdentifier then
    local err, res = async.request(client, 'java/getChangeSignatureInfo', params, buf)

    if err or not res then
      util.error('Cannot change the signature here')
      return
    end

    if res.errorMessage then
      util.warn(res.errorMessage)
      return
    end

    sig = res
  end

  local lines = {
    'Access: ' .. (sig.modifier or 'public'),
    'Name: ' .. sig.methodName,
    'Return: ' .. sig.returnType,
    'Parameters:',
  }

  for _, p in ipairs(sig.parameters or {}) do
    table.insert(lines, ('- %d: %s %s'):format(p.originalIndex, p.type, p.name))
  end

  table.insert(lines, 'Exceptions:')

  for _, e in ipairs(sig.exceptions or {}) do
    table.insert(lines, ('- %s'):format(type(e) == 'table' and e.type or e))
  end

  vim.list_extend(lines, {
    '',
    '# Edit, then :w to apply or :q! to cancel.',
    '# Existing parameter:  - <index>: <type> <name>   (keep the index, reorder lines freely)',
    '# New parameter:       - <type> <name> <default value>',
    '# Exception:           - <type>',
  })

  local ebuf = vim.api.nvim_create_buf(false, true)
  vim.bo[ebuf].buftype = 'acwrite'
  vim.bo[ebuf].bufhidden = 'wipe'
  pcall(vim.api.nvim_buf_set_name, ebuf, 'java-tools://change-signature/' .. sig.methodName)
  vim.api.nvim_buf_set_lines(ebuf, 0, -1, false, lines)
  vim.bo[ebuf].modified = false

  local width = math.min(100, math.floor(vim.o.columns * 0.8))
  local height = math.min(#lines + 2, math.floor(vim.o.lines * 0.7))
  vim.api.nvim_open_win(ebuf, true, {
    relative = 'editor',
    border = 'rounded',
    width = width,
    height = height,
    row = math.floor((vim.o.lines - height) / 2),
    col = math.floor((vim.o.columns - width) / 2),
    title = ' Change signature ',
    title_pos = 'center',
  })
  vim.bo[ebuf].filetype = 'java-tools-signature'

  vim.api.nvim_create_autocmd('BufWriteCmd', {
    buffer = ebuf,
    callback = function()
      local parsed = M.parse_signature(vim.api.nvim_buf_get_lines(ebuf, 0, -1, false), sig)
      vim.bo[ebuf].modified = false
      vim.cmd('close')

      async.run(function()
        support.refactor_edit(client, {
          command = cmd_name,
          context = params,
          options = support.format_opts(buf),
          commandArguments = {
            sig.methodIdentifier,
            false,
            parsed.name,
            parsed.access,
            parsed.return_type,
            parsed.parameters,
            parsed.exceptions,
            false,
          },
        }, buf)
      end)
    end,
  })
end

---Reads the change-signature buffer back. Pure, for the specs.
---@param lines string[]
---@param sig table the original signature info
---@return { access: string, name: string, return_type: string, parameters: table[], exceptions: table[] }
function M.parse_signature(lines, sig)
  local out = {
    access = sig.modifier,
    name = sig.methodName,
    return_type = sig.returnType,
    parameters = {},
    exceptions = {},
  }
  local section
  local next_index = #(sig.parameters or {})

  for _, line in ipairs(lines) do
    if line:match('^#') or line == '' then
      goto continue
    end

    if line:match('^Access:') then
      out.access = vim.trim(line:sub(8))
    elseif line:match('^Name:') then
      out.name = vim.trim(line:sub(6))
    elseif line:match('^Return:') then
      out.return_type = vim.trim(line:sub(8))
    elseif line:match('^Parameters:') then
      section = 'parameters'
    elseif line:match('^Exceptions:') then
      section = 'exceptions'
    elseif section == 'parameters' and line:match('^%- ') then
      local idx, ptype, pname = line:match('^%- (%d+):%s*(.-)%s+([%w_$]+)%s*$')

      if idx then
        table.insert(out.parameters, { originalIndex = tonumber(idx), type = ptype, name = pname })
      else
        local t, n, default = line:match('^%- (%S+)%s+([%w_$]+)%s*(.*)$')

        if t then
          table.insert(out.parameters, { originalIndex = next_index, type = t, name = n, defaultValue = default })
          next_index = next_index + 1
        end
      end
    elseif section == 'exceptions' and line:match('^%- ') then
      local t = vim.trim(line:sub(3))
      local handle

      for _, e in ipairs(sig.exceptions or {}) do
        if type(e) == 'table' and e.type == t then
          handle = e.typeHandleIdentifier
        end
      end

      table.insert(out.exceptions, { type = t, typeHandleIdentifier = handle })
    end

    ::continue::
  end

  return out
end

return M
