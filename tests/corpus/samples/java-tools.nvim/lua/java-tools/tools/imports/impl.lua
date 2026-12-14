---@mod java-tools.tools.imports.impl auto import, the work
---
---@brief [[
---jdtls reports an unresolved type as problem 16777218 and an unresolved name as
---570425394. For each one it offers "Import 'Name' (package)" quick fixes. One fix
---is applied on its own, several become a hint and a picker.
---@brief ]]

local config = require('java-tools.config.internal')
local jdtls = require('java-tools.core.jdtls')

local M = {}

local UNRESOLVED = { ['16777218'] = true, ['570425394'] = true }
local DEFAULT_EXCLUDE = { '^java%.awt', '^sun%.', '^com%.sun%.', '^jdk%.internal' }

local ns = vim.api.nvim_create_namespace('java-tools.imports')

-- Names already looked at for a buffer version, so one change asks jdtls once.
local asked = {} ---@type table<integer, { tick: integer, names: table<string, boolean> }>

-- How many classes each ambiguous name has, so its hint survives a diagnostics refresh.
local choices = {} ---@type table<integer, table<string, integer>>

---@class java-tools.imports.Candidate
---@field title string
---@field package string
---@field action lsp.CodeAction|lsp.Command

---@param buf integer
---@return vim.Diagnostic[]
local function unresolved(buf)
  local client = jdtls.client(buf)

  if not client then
    return {}
  end

  local out = {}
  local namespace = vim.lsp.diagnostic.get_namespace(client.id)

  for _, d in ipairs(vim.diagnostic.get(buf, { namespace = namespace })) do
    if UNRESOLVED[tostring(d.code)] then
      table.insert(out, d)
    end
  end

  return out
end

---@param pkg string
---@return boolean
local function excluded(pkg)
  for _, pattern in ipairs(config.tool('imports').exclude or DEFAULT_EXCLUDE) do
    if pkg:match(pattern) then
      return true
    end
  end

  return false
end

---The import quick fixes jdtls offers for a diagnostic, through a callback.
---@param buf integer
---@param d vim.Diagnostic
---@param cb fun(candidates: java-tools.imports.Candidate[])
local function candidates(buf, d, cb)
  local client = jdtls.client(buf)

  if not client then
    return cb {}
  end

  local lsp_diagnostic = d.user_data and d.user_data.lsp
  local line = vim.api.nvim_buf_get_lines(buf, d.lnum, d.lnum + 1, false)[1] or ''
  local start = require('java-tools.core.util').to_lsp(line, d.lnum, d.col, client.offset_encoding)
  local finish =
    require('java-tools.core.util').to_lsp(line, d.end_lnum or d.lnum, d.end_col or d.col, client.offset_encoding)

  local params = {
    textDocument = { uri = vim.uri_from_bufnr(buf) },
    range = { start = start, ['end'] = finish },
    context = { diagnostics = { lsp_diagnostic }, only = { 'quickfix' }, triggerKind = 2 },
  }

  ---@diagnostic disable-next-line: param-type-mismatch
  client:request('textDocument/codeAction', params, function(err, actions)
    local found = {}

    for _, action in ipairs(not err and actions or {}) do
      local title = action.title or ''
      local pkg = title:match("^Import '[^']+' %(([%w_.]+)%)$")

      if pkg and not excluded(pkg) then
        table.insert(found, { title = title, package = pkg, action = action })
      end
    end

    cb(found)
  end, buf)
end

-- A buffer with an import on its way. One at a time: each import moves the lines the
-- next one was computed for.
M.busy = {} ---@type table<integer, boolean>

---Whether the buffer is still the text an edit was made for.
---@param buf integer
---@param tick integer
---@return boolean
local function current(buf, tick)
  return vim.api.nvim_buf_is_valid(buf) and vim.b[buf].changedtick == tick
end

---Applies an import fix made for the buffer at `tick`. A fix for older text is dropped:
---the next diagnostics run asks again with the new text.
---@param buf integer
---@param action lsp.CodeAction|lsp.Command
---@param tick integer
local function apply(buf, action, tick)
  local client = jdtls.client(buf)

  if not client or not current(buf, tick) then
    return
  end

  -- jdtls sends quick fixes without their edit and fills it in on codeAction/resolve.
  if not action.edit and not action.command and action.data then
    M.busy[buf] = true

    ---@diagnostic disable-next-line: param-type-mismatch
    client:request('codeAction/resolve', action, function(err, resolved)
      M.busy[buf] = nil

      if not err and resolved and (resolved.edit or resolved.command) then
        apply(buf, resolved, tick)
      end
    end, buf)

    return
  end

  if action.edit then
    vim.lsp.util.apply_workspace_edit(action.edit, client.offset_encoding)
  end

  local command = action.command

  if type(command) == 'table' then
    client:exec_cmd(command, { bufnr = buf })
  elseif type(command) == 'string' then
    client:exec_cmd(action --[[@as lsp.Command]], { bufnr = buf })
  end
end

---When exactly one candidate comes from the JDK, it wins, so java.util.List beats
---org.hibernate.mapping.List. Otherwise every candidate stays.
---@param found java-tools.imports.Candidate[]
---@return java-tools.imports.Candidate[]
function M.prefer_jdk(found)
  local jdk = vim.tbl_filter(function(c)
    return c.package:match('^java%.') or c.package:match('^javax%.')
  end, found)

  return #jdk == 1 and jdk or found
end

---Name under a diagnostic, like `LocalDate`.
---@param buf integer
---@param d vim.Diagnostic
---@return string
local function name_of(buf, d)
  local line = vim.api.nvim_buf_get_lines(buf, d.lnum, d.lnum + 1, false)[1] or ''
  return line:sub(d.col + 1, d.end_col or #line)
end

---Marks a line whose name could come from several packages.
---@param buf integer
---@param row integer
---@param name string
---@param count integer
local function hint(buf, row, name, count)
  local decor = require('java-tools.core.decor')

  if not decor.is('inline_hints') then
    return
  end

  local prefix = config.keymaps and config.keymaps.prefix or '<leader>j'
  local text = ('  import %s? %d choices, %sii'):format(name, count, prefix)

  pcall(vim.api.nvim_buf_set_extmark, buf, ns, row, 0, {
    virt_text = { { text, decor.HL } },
    virt_text_pos = 'eol',
  })
end

---Imports what is unambiguous and marks the rest. `ask` opens the picker for the rest.
---@param buf integer
---@param ask? boolean
function M.resolve_all(buf, ask)
  if not vim.api.nvim_buf_is_valid(buf) then
    return
  end

  local tick = vim.b[buf].changedtick
  local state = asked[buf]

  if not state or state.tick ~= tick or ask then
    state = { tick = tick, names = {} }
    asked[buf] = state
  end

  vim.api.nvim_buf_clear_namespace(buf, ns, 0, -1)
  choices[buf] = choices[buf] or {}

  for _, d in ipairs(unresolved(buf)) do
    local name = name_of(buf, d)
    local known = choices[buf][name]

    if known and known > 1 then
      hint(buf, d.lnum, name, known)
    end

    if name ~= '' and not state.names[name] then
      state.names[name] = true

      candidates(buf, d, function(found)
        -- The buffer may have moved on while jdtls answered, or another import is on its way.
        if not current(buf, tick) or M.busy[buf] then
          return
        end

        found = M.prefer_jdk(found)

        choices[buf][name] = #found

        if #found == 1 then
          apply(buf, found[1].action, tick)
        elseif #found > 1 then
          hint(buf, d.lnum, name, #found)

          if ask then
            M.choose(buf, name, found)
          end
        end
      end)
    end
  end
end

---Picks the package for `name` from its candidates.
---@param buf integer
---@param name string
---@param found java-tools.imports.Candidate[]
function M.choose(buf, name, found)
  local tick = vim.b[buf].changedtick

  vim.ui.select(found, {
    prompt = 'Import ' .. name .. ' from',
    format_item = function(c)
      return c.package .. '.' .. name
    end,
  }, function(c)
    if c and not current(buf, tick) then
      require('java-tools.core.util').warn('The file changed while you picked. Import ' .. name .. ' again.')
    elseif c then
      apply(buf, c.action, tick)
    end
  end)
end

---Imports the unresolved name under the cursor, asking which package when needed.
function M.pick()
  local buf = vim.api.nvim_get_current_buf()
  local row, col = unpack(vim.api.nvim_win_get_cursor(0))
  row = row - 1

  for _, d in ipairs(unresolved(buf)) do
    if d.lnum == row and col >= d.col and col <= (d.end_col or d.col) then
      local tick = vim.b[buf].changedtick

      candidates(buf, d, function(found)
        if #found == 0 then
          require('java-tools.core.util').warn('No class named ' .. name_of(buf, d) .. ' to import')
        elseif #found == 1 then
          apply(buf, found[1].action, tick)
        else
          M.choose(buf, name_of(buf, d), found)
        end
      end)

      return
    end
  end

  -- No unresolved name at the cursor: resolve the whole file instead.
  M.resolve_all(buf, true)
end

local pending = {} ---@type table<integer, boolean>

---@param buf integer
local function schedule(buf)
  if pending[buf] then
    return
  end

  pending[buf] = true

  vim.defer_fn(function()
    pending[buf] = nil

    -- Never while typing: an import shifts lines under the cursor.
    if vim.api.nvim_buf_is_valid(buf) and not vim.api.nvim_get_mode().mode:match('^i') then
      M.resolve_all(buf)
    end
  end, 300)
end

---Watches jdtls diagnostics of Java buffers.
function M.watch()
  local group = vim.api.nvim_create_augroup('java-tools.imports', { clear = true })

  vim.api.nvim_create_autocmd('DiagnosticChanged', {
    group = group,
    callback = function(args)
      if vim.bo[args.buf].filetype == 'java' then
        schedule(args.buf)
      end
    end,
  })

  vim.api.nvim_create_autocmd('InsertLeave', {
    group = group,
    pattern = '*.java',
    callback = function(args)
      schedule(args.buf)
    end,
  })
end

return M
