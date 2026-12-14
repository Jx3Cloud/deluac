---@mod java-tools.tools.refactor.impl refactorings through jdtls
---
---@brief [[
---Extract, inline, change signature, move and the rest, with the prompts jdtls needs.
---@brief ]]
local async = require('java-tools.core.async')
local move = require('java-tools.tools.refactor.impl.move')
local signature = require('java-tools.tools.refactor.impl.signature')
local support = require('java-tools.tools.refactor.impl.support')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {
  params = support.params,
  move = move.move,
  change_signature = signature.change_signature,
  parse_signature = signature.parse_signature,
}

---Runs one of jdtls' refactoring commands.
---@param command string extractMethod, extractVariable, extractConstant, extractField, extractInterface, ...
---@param buf integer
---@param params table code action params
---@param info? table command info jdtls sent with the code action
---@param name? string|fun(): string Rename the result to this afterwards.
function M.apply(command, buf, params, info, name)
  local client = support.client_of(buf)

  if not client then
    util.warn('jdtls is not running for this buffer')
    return
  end

  async.run(function()
    local args = {}

    if command == 'extractField' then
      if support.is_empty(params.range) then
        local expr = support.infer(client, command, params, buf)

        if not expr then
          return
        end

        local scope, ok = support.pick_scope(expr.params)

        if not ok then
          return
        end

        if scope then
          table.insert(args, scope)
        end

        table.insert(args, expr)
      else
        local scope, ok = support.pick_scope(info and info.initializedScopes)

        if not ok then
          return
        end

        if scope then
          table.insert(args, scope)
        end
      end
    elseif command == 'convertVariableToField' then
      local scope, ok = support.pick_scope(info and info.initializedScopes)

      if not ok then
        return
      end

      if scope then
        table.insert(args, scope)
      end
    elseif
      vim.list_contains(
        { 'extractMethod', 'extractVariable', 'extractVariableAllOccurrence', 'extractConstant' },
        command
      )
    then
      if support.is_empty(params.range) then
        local expr = support.infer(client, command, params, buf)

        if not expr then
          return
        end

        table.insert(args, expr)
      end
    elseif command == 'extractInterface' then
      local err, status = async.request(client, 'java/checkExtractInterfaceStatus', params, buf)

      if err or not status then
        util.error('Cannot extract an interface here')
        return
      end

      local members = ui.pick_many(status.members or {}, 'Members of the interface', function(m)
        return m.parameters and ('%s(%s)'):format(m.name, table.concat(m.parameters, ', ')) or m.name
      end)

      if not members or #members == 0 then
        return
      end

      local iname = ui.input('Interface name', status.subTypeName)

      if not iname then
        return
      end

      local dests = vim.tbl_get(status, 'destinationResponse', 'destinations') or {}
      table.sort(dests, function(a, b)
        return (a.isParentOfSelectedFile and 0 or 1) < (b.isParentOfSelectedFile and 0 or 1)
      end)
      local dest = ui.pick_one(dests, 'Package', function(d)
        return (d.isParentOfSelectedFile and '* ' or '') .. d.displayName .. '  ' .. (d.path or '')
      end, true)

      if not dest then
        return
      end

      args = {
        vim.tbl_map(function(m)
          return m.handleIdentifier
        end, members),
        iname,
        dest,
      }
    elseif command == 'changeSignature' then
      return M.change_signature(client, buf, params, info)
    end

    local n = type(name) == 'function' and name() or name

    support.refactor_edit(client, {
      command = command,
      context = params,
      options = support.format_opts(buf),
      commandArguments = args,
    }, buf, type(n) == 'string' and n ~= '' and n or nil)
  end)
end

---The `java.action.applyRefactoringCommand` client command.
---@param cmd lsp.Command
---@param ctx table
function M.client_command(cmd, ctx)
  local args = cmd.arguments or {}
  local command, params, info = args[1], args[2], args[3]
  local buf = ctx.bufnr or vim.api.nvim_get_current_buf()
  params = (type(params) == 'table' and params.textDocument) and params or ctx.params

  if
    command == 'moveFile'
    or command == 'moveInstanceMethod'
    or command == 'moveStaticMember'
    or command == 'moveType'
  then
    return M.move(command, buf, params, info)
  end

  M.apply(command, buf, params, info)
end

---`java.action.rename`: jdtls put the cursor somewhere new and wants a rename there.
---@param cmd lsp.Command
---@param ctx table
function M.rename_at(cmd, ctx)
  local target = (cmd.arguments or {})[1]

  if type(target) ~= 'table' or not target.uri then
    return
  end

  local buf = vim.uri_to_bufnr(target.uri)

  if buf ~= vim.api.nvim_get_current_buf() then
    return
  end

  local text = util.buf_text(buf)
  -- jdtls counts the offset in UTF-16 code units of the whole document.
  local byte = vim.str_byteindex(text, 'utf-16', target.offset, false)
  local row, col = util.offset_to_pos(text, byte + 1)
  pcall(vim.api.nvim_win_set_cursor, 0, { row + 1, col })

  -- One rename, a moment after the edit, so jdtls has the edited text first.
  -- With a name given up front it renames straight away instead of asking.
  vim.defer_fn(function()
    if vim.api.nvim_get_current_buf() == buf then
      vim.lsp.buf.rename(ctx and ctx.rename_to or nil, { name = 'jdtls' })
    end
  end, 50)
end

---Organize imports, asking when a name is ambiguous.
---@param buf integer
function M.organize_imports(buf)
  local client = support.client_of(buf)

  if not client then
    return
  end

  local busy = require('java-tools.tools.imports.impl').busy

  async.run(function()
    busy[buf] = true

    -- An edit made for older text would land on the wrong lines, so a file that changed
    -- while jdtls worked is asked about again.
    for _ = 1, 3 do
      local tick = vim.b[buf].changedtick
      local err, edit = async.request(client, 'java/organizeImports', M.params(buf), buf)

      if err then
        busy[buf] = nil
        util.error('Organize imports: ' .. (err.message or vim.inspect(err)))
        return
      end

      if not vim.api.nvim_buf_is_valid(buf) then
        break
      end

      if vim.b[buf].changedtick == tick then
        if edit then
          vim.lsp.util.apply_workspace_edit(edit, 'utf-16')
        end

        break
      end
    end

    busy[buf] = nil
  end)
end

---Runs the first code action of a kind (inline, introduce parameter, ...).
---@param kind string
---@param title_pattern? string
---@param opts? table range options
function M.code_action(kind, title_pattern, opts)
  local buf = vim.api.nvim_get_current_buf()
  local params = M.params(buf, opts)

  vim.lsp.buf.code_action {
    context = { only = { kind }, diagnostics = {} },
    range = opts and opts.range == 2 and {
      start = { opts.line1, 0 },
      ['end'] = { opts.line2, #(vim.api.nvim_buf_get_lines(buf, opts.line2 - 1, opts.line2, false)[1] or '') },
    } or nil,
    filter = function(a)
      return title_pattern == nil or (a.title or ''):lower():find(title_pattern) ~= nil
    end,
    apply = true,
  }

  return params
end

return M
