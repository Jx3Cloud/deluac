---@mod java-tools.tools.refactor.impl.move move refactorings
---
---@brief [[
---Moves a file to a package, a type to a new file or another class, a static member, or an
---instance method to a field or parameter.
---@brief ]]

local async = require('java-tools.core.async')
local support = require('java-tools.tools.refactor.impl.support')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

---Searches symbols for move destinations.
local function search_types(client, buf, project_name)
  local err, res =
    async.request(client, 'java/searchSymbols', { query = '*', projectName = project_name, sourceOnly = true }, buf)

  if err then
    util.error(err.message)
    return {}
  end

  return res or {}
end

---Move refactorings: a file to a package, a type, a static member or an instance method.
function M.move(command, buf, params, info)
  local client = support.client_of(buf)

  if not client then
    return
  end

  async.run(function()
    local function do_move(move_params)
      local err, result = async.request(client, 'java/move', move_params, buf)

      if err then
        util.error('Move failed: ' .. (err.message or vim.inspect(err)))
        return
      end

      support.apply_result(client, result, buf)
    end

    if command == 'moveFile' then
      local uri = (info and info.uri) or params.textDocument.uri
      local err, res = async.request(
        client,
        'java/getMoveDestinations',
        { moveKind = 'moveResource', sourceUris = { uri }, params = vim.NIL },
        buf
      )

      if err or not res or not res.destinations then
        util.error('No packages to move to: ' .. (err and err.message or (res and res.errorMessage) or ''))
        return
      end

      local dests = vim.tbl_filter(function(d)
        return not d.isDefaultPackage
      end, res.destinations)
      local dest = ui.pick_one(dests, 'Move to package', function(d)
        local set = (d.path or ''):match('src/(%a+)/') or ''
        return ('%s%s  %s %s'):format(d.isParentOfSelectedFile and '* ' or '', d.displayName, d.project or '', set)
      end)

      if dest then
        do_move {
          moveKind = 'moveResource',
          sourceUris = { uri },
          params = params,
          destination = dest,
          updateReferences = true,
        }
      end
    elseif command == 'moveInstanceMethod' then
      local err, res = async.request(
        client,
        'java/getMoveDestinations',
        { moveKind = 'moveInstanceMethod', sourceUris = { params.textDocument.uri }, params = params },
        buf
      )

      if err or not res or not res.destinations or #res.destinations == 0 then
        util.error('No destinations: ' .. (err and err.message or (res and res.errorMessage) or ''))
        return
      end

      local dest = ui.pick_one(res.destinations, 'Move method to', function(d)
        return (d.isField and 'field ' or 'parameter ') .. d.type .. ' ' .. d.name
      end)

      if dest then
        do_move {
          moveKind = 'moveInstanceMethod',
          sourceUris = { params.textDocument.uri },
          params = params,
          destination = dest,
          updateReferences = true,
        }
      end
    elseif command == 'moveStaticMember' or command == 'moveType' then
      local kind = command

      if command == 'moveType' then
        local kinds = info and info.supportedDestinationKinds or { 'newFile', 'class' }
        local pick = ui.pick_one(kinds, 'Move type', function(k)
          return k == 'newFile' and 'To a new file' or 'Into another class'
        end, true)

        if not pick then
          return
        end

        if pick == 'newFile' then
          return do_move { moveKind = 'moveTypeToNewFile', sourceUris = { params.textDocument.uri }, params = params }
        end

        kind = 'moveTypeToClass'
      end

      local symbols = search_types(client, buf, info and info.projectName)
      local enclosing = info and info.enclosingTypeName
      symbols = vim.tbl_filter(function(s)
        local full = s.containerName and (s.containerName .. '.' .. s.name) or s.name
        return full ~= enclosing
      end, symbols)

      local dest = ui.pick_one(symbols, 'Move to class', function(s)
        return (s.containerName and (s.containerName .. '.') or '') .. s.name
      end)

      if dest then
        do_move { moveKind = kind, sourceUris = { params.textDocument.uri }, params = params, destination = dest }
      end
    end
  end)
end

return M
