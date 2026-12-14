---@mod java-tools.tools.refactor.safe_delete safe delete
---
---@brief [[
---Deletes the class, method, field or constructor under the cursor only when nothing
---uses it. It works from a usage too: the declaration is found first.
---
---With no usages it asks once, then removes the member with its annotations and
---javadoc, or the whole file for a top-level class. With usages it opens a panel of
---them instead:
---
---  <CR>  jump to the usage     Q  usages to the quickfix list
---  D     delete anyway         q  cancel
---@brief ]]

local async = require('java-tools.core.async')
local jdtls = require('java-tools.core.jdtls')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

local KINDS = {
  [5] = 'class',
  [6] = 'method',
  [8] = 'field',
  [9] = 'constructor',
  [10] = 'enum',
  [11] = 'interface',
  [22] = 'enum constant',
  [23] = 'record',
}

---@param pos lsp.Position
---@param range lsp.Range
---@return boolean
local function contains(range, pos)
  local s, e = range.start, range['end']

  if pos.line < s.line or pos.line > e.line then
    return false
  end

  if pos.line == s.line and pos.character < s.character then
    return false
  end

  return not (pos.line == e.line and pos.character > e.character)
end

---The innermost symbol whose name sits at `pos`, and whether it is top-level.
---@param symbols lsp.DocumentSymbol[]
---@param pos lsp.Position
---@return lsp.DocumentSymbol|nil symbol, boolean top_level
function M.symbol_at(symbols, pos)
  local function walk(list, depth)
    for _, s in ipairs(list or {}) do
      if contains(s.range, pos) then
        local inner, inner_top = walk(s.children, depth + 1)

        if inner then
          return inner, inner_top
        end

        if s.selectionRange and contains(s.selectionRange, pos) then
          return s, depth == 0
        end
      end
    end
  end

  return walk(symbols, 0)
end

---Usages that are outside the declaration itself, so recursion doesn't count.
---@param refs lsp.Location[]
---@param uri string
---@param range lsp.Range
---@return lsp.Location[]
function M.outside(refs, uri, range)
  return vim.tbl_filter(function(ref)
    return ref.uri ~= uri or not contains(range, ref.range.start)
  end, refs or {})
end

---The lines a member takes, widened to whole lines and one blank line around it,
---so no double blank line is left behind.
---@param lines string[]
---@param range lsp.Range
---@return integer first, integer last 0-based, inclusive
function M.lines_of(lines, range)
  local first, last = range.start.line, range['end'].line

  -- Javadoc and annotations jdtls may leave out of the range.
  while first > 0 do
    local above = vim.trim(lines[first] or '')

    if above:match('^@') or above:match('^%*') or above:match('^/%*%*') or above:match('%*/$') then
      first = first - 1
    else
      break
    end
  end

  local blank_before = first > 0 and vim.trim(lines[first] or '') == ''
  local blank_after = vim.trim(lines[last + 2] or 'x') == ''

  if blank_after and (blank_before or first == 0) then
    last = last + 1
  elseif blank_before and not blank_after then
    first = first - 1
  end

  return first, last
end

---@param client vim.lsp.Client
---@param path string
local function forget(client, path)
  -- 3 is Deleted.
  client:notify('workspace/didChangeWatchedFiles', { changes = { { uri = vim.uri_from_fname(path), type = 3 } } })
end

---@param client vim.lsp.Client
---@param buf integer
---@param symbol lsp.DocumentSymbol
---@param top_level boolean
local function delete(client, buf, symbol, top_level)
  local path = vim.api.nvim_buf_get_name(buf)
  local kind = KINDS[symbol.kind] or 'symbol'
  local is_type = kind == 'class' or kind == 'interface' or kind == 'enum' or kind == 'record'

  if top_level and is_type and vim.fn.fnamemodify(path, ':t:r') == symbol.name then
    vim.fn.delete(path)

    for _, win in ipairs(util.wins_of(buf)) do
      vim.api.nvim_win_call(win, function()
        vim.cmd('enew')
      end)
    end

    pcall(vim.api.nvim_buf_delete, buf, { force = true })
    forget(client, path)
    util.notify('Deleted ' .. vim.fn.fnamemodify(path, ':t'))
    return
  end

  local lines = vim.api.nvim_buf_get_lines(buf, 0, -1, false)
  local first, last = M.lines_of(lines, symbol.range)
  vim.api.nvim_buf_set_lines(buf, first, last + 1, false, {})
  util.notify(('Deleted %s %s'):format(kind, symbol.name))
end

---@param refs lsp.Location[]
---@param symbol lsp.DocumentSymbol
---@param on_delete fun()
local function show_usages(refs, symbol, on_delete)
  local nodes = {}

  for _, ref in ipairs(refs) do
    local path = vim.uri_to_fname(ref.uri)
    local row = ref.range.start.line
    local text = vim.trim((vim.fn.readfile(path, '', row + 1)[row + 1] or ''))

    table.insert(nodes, {
      text = vim.fn.fnamemodify(path, ':t') .. ':' .. (row + 1),
      detail = text,
      hl = 'Directory',
      data = ref,
      action = function()
        vim.cmd('wincmd p')
        util.jump(path, row, ref.range.start.character)
      end,
    })
  end

  require('java-tools.java.panel').open {
    name = 'java-tools://safe-delete',
    title = ('%d usages of %s. D deletes anyway'):format(#refs, symbol.name),
    build = function()
      return nodes
    end,
    keys = {
      {
        'Q',
        'Usages to the quickfix list',
        function()
          vim.fn.setqflist(
            {},
            ' ',
            { title = 'Usages of ' .. symbol.name, items = vim.lsp.util.locations_to_items(refs, 'utf-16') }
          )
          vim.cmd('close')
          vim.cmd('copen')
        end,
      },
      {
        'D',
        'Delete anyway',
        function()
          vim.cmd('close')
          on_delete()
        end,
      },
    },
  }
end

---Safe delete of the symbol under the cursor.
function M.run()
  local buf = vim.api.nvim_get_current_buf()
  local client = jdtls.client(buf)

  if not client then
    util.warn('jdtls is not running')
    return
  end

  local params = vim.lsp.util.make_position_params(0, 'utf-16')

  async.run(function()
    local _, defs = async.request(client, 'textDocument/definition', params, buf)
    local def = defs and (defs[1] or defs)
    local uri = def and (def.uri or def.targetUri)
    local range = def and (def.targetSelectionRange or def.range)

    if not uri or not range then
      util.warn('Nothing to delete under the cursor')
      return
    end

    if not vim.startswith(uri, 'file://') then
      util.warn('Only code of this project can be deleted')
      return
    end

    local target = vim.uri_to_bufnr(uri)
    vim.fn.bufload(target)

    local _, symbols = async.request(client, 'textDocument/documentSymbol', { textDocument = { uri = uri } }, buf)
    local symbol, top_level = M.symbol_at(symbols or {}, range.start)

    if not symbol or not KINDS[symbol.kind] then
      util.warn('Put the cursor on a class, method, field or constructor')
      return
    end

    local _, refs = async.request(client, 'textDocument/references', {
      textDocument = { uri = uri },
      position = symbol.selectionRange.start,
      context = { includeDeclaration = false },
    }, buf)

    local usages = M.outside(refs, uri, symbol.range)
    local label = (KINDS[symbol.kind] or 'symbol') .. ' ' .. symbol.name

    if #usages > 0 then
      show_usages(usages, symbol, function()
        delete(client, target, symbol, top_level)
      end)
      return
    end

    if ui.confirm(('Delete %s? Nothing uses it.'):format(label)) then
      delete(client, target, symbol, top_level)
    end
  end)
end

return M
