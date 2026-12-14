---@mod java-tools.tools.search.impl symbol search
---
---@brief [[
---Live symbol search over the project and every library on its classpath.
---
---It uses the first picker it finds: Telescope, then Snacks, then fzf-lua, then a
---prompt followed by |vim.ui.select|. Library results open as source or decompiled
---code through the decompile tool.
---@brief ]]

local async = require('java-tools.core.async')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

local K = vim.lsp.protocol.SymbolKind

---Symbol kinds that count as types.
M.TYPE_KINDS = {
  [K.Class] = true,
  [K.Interface] = true,
  [K.Enum] = true,
  [K.Struct] = true,
  [K.TypeParameter] = false,
}

---Names Telescope uses for those kinds.
local TYPE_NAMES = { 'Class', 'Interface', 'Enum', 'Struct' }

---@param client vim.lsp.Client
---@param buf integer
---@param query string
---@param types_only boolean
---@return table[] symbols
local function query_symbols(client, buf, query, types_only)
  local err, res = async.request(client, 'workspace/symbol', { query = query }, buf)

  if err then
    util.error('Symbol search failed: ' .. (err.message or vim.inspect(err)))
    return {}
  end

  res = res or {}

  if types_only then
    res = vim.tbl_filter(function(s)
      return M.TYPE_KINDS[s.kind] == true
    end, res)
  end

  return res
end

---Label for a symbol: kind, name and where it comes from.
---@param s table SymbolInformation or WorkspaceSymbol
---@return string
function M.label(s)
  local kind = K[s.kind] or '?'
  local uri = s.location and s.location.uri or ''
  local where = s.containerName or ''

  if uri:match('^jdt://') then
    local jar = uri:match('jdt://contents/([^/]+)/') or 'library'
    where = where .. '  [' .. jar .. ']'
  end

  return ('%-10s %s  %s'):format(kind, s.name, where)
end

local function open_symbol(s)
  local loc = s.location

  if not loc then
    return
  end

  if not loc.range then
    loc = vim.tbl_extend(
      'force',
      loc,
      { range = { start = { line = 0, character = 0 }, ['end'] = { line = 0, character = 0 } } }
    )
  end

  vim.lsp.util.show_document(loc, 'utf-16', { focus = true })
end

---Fallback: ask for a query, then pick from the results.
local function prompt_and_pick(client, buf, types_only, query)
  async.run(function()
    query = query or ui.input(types_only and 'Class' or 'Symbol')

    if not query then
      return
    end

    local res = query_symbols(client, buf, query, types_only)

    if #res == 0 then
      local later = require('java-tools.core.jdtls').indexing(client) and ': jdtls is still indexing' or ''
      util.notify('Nothing matches ' .. query .. later)
      return
    end

    local s = ui.pick_one(res, (types_only and 'Classes' or 'Symbols') .. ' matching ' .. query, M.label, true)

    if s then
      open_symbol(s)
    end
  end)
end

---Searches as you type.
---@param types_only boolean classes only
---@param query? string start with this query (skips the live picker in the fallback)
function M.live(types_only, query)
  local buf = vim.api.nvim_get_current_buf()
  local client = require('java-tools.core.jdtls').client(buf)

  if not client then
    util.warn('jdtls is not running')
    return
  end

  -- workspace/symbol goes to the client of the current buffer, so search from a buffer jdtls owns.
  local jbuf = client.attached_buffers[buf] and buf or require('java-tools.core.jdtls').client_buf(client)

  if query then
    return prompt_and_pick(client, jbuf, types_only, query)
  end

  local ok_tele, builtin = pcall(require, 'telescope.builtin')

  if ok_tele then
    local run = function()
      builtin.lsp_dynamic_workspace_symbols {
        prompt_title = types_only and 'Java classes' or 'Java symbols',
        symbols = types_only and vim.tbl_map(string.lower, TYPE_NAMES) or nil,
        fname_width = 50,
      }
    end

    if jbuf ~= buf then
      vim.api.nvim_buf_call(jbuf, run)
    else
      run()
    end

    return
  end

  local ok_snacks, snacks = pcall(require, 'snacks')

  if ok_snacks and snacks.picker and snacks.picker.lsp_workspace_symbols then
    snacks.picker.lsp_workspace_symbols {
      title = types_only and 'Java classes' or 'Java symbols',
      filter = types_only and { java = TYPE_NAMES } or nil,
      live = true,
    }
    return
  end

  local ok_fzf, fzf = pcall(require, 'fzf-lua')

  if ok_fzf then
    fzf.lsp_live_workspace_symbols { prompt = types_only and 'Classes> ' or 'Symbols> ' }
    return
  end

  prompt_and_pick(client, jbuf, types_only)
end

---Members of the class in this buffer, inherited ones too.
function M.members()
  local buf = vim.api.nvim_get_current_buf()
  local client = require('java-tools.core.jdtls').client(buf)

  if not client then
    util.warn('jdtls is not running')
    return
  end

  local win = vim.api.nvim_get_current_win()

  async.run(function()
    local params = vim.lsp.util.make_position_params(win, 'utf-16')
    local err, res = async.request(client, 'java/extendedDocumentSymbol', params, buf)

    if err or not res then
      util.error('Could not list members: ' .. (err and err.message or 'no result'))
      return
    end

    local items = {}

    local function walk(list, path)
      for _, s in ipairs(list) do
        table.insert(items, { s = s, path = path })

        if s.children then
          walk(s.children, path == '' and s.name or (path .. '.' .. s.name))
        end
      end
    end

    walk(res, '')

    local pick = ui.pick_one(items, 'Members', function(it)
      local own = it.s.uri == nil or it.s.uri == vim.uri_from_bufnr(buf)
      return ('%-12s %s%s%s'):format(
        K[it.s.kind] or '?',
        it.path ~= '' and (it.path .. '.') or '',
        it.s.name,
        own and '' or '  (inherited)'
      )
    end)

    if not pick then
      return
    end

    local uri = pick.s.uri or vim.uri_from_bufnr(buf)
    vim.lsp.util.show_document({ uri = uri, range = pick.s.selectionRange or pick.s.range }, 'utf-16', { focus = true })
  end)
end

---Jumps to the method this one overrides.
function M.super_implementation()
  local buf = vim.api.nvim_get_current_buf()
  local client = require('java-tools.core.jdtls').client(buf)

  if not client then
    return
  end

  async.run(function()
    local params = { type = 'superImplementation', position = vim.lsp.util.make_position_params(0, 'utf-16') }
    local err, res = async.request(client, 'java/findLinks', params, buf)

    if err then
      util.error(err.message)
      return
    end

    if not res or #res == 0 then
      util.notify('No super implementation')
      return
    end

    vim.lsp.util.show_document(res[1], 'utf-16', { focus = true })
  end)
end

return M
