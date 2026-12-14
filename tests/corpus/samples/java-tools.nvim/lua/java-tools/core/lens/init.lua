---@mod java-tools.lens code lenses at the end of the line
---
---@brief [[
---Draws the code lenses of every attached client (jdtls, the plugin's own `java-tools` server and
---the Spring Boot server) in Java buffers, in place of Neovim's own lens display, which puts
---them on virtual lines above the code. All the lenses of a line become one dim text at the end
---of that line, so the code never moves: `▶ Run  Debug  1 reference`. A mouse click on a title
---runs its command (see `java-tools.lens.click`).
---
---A client that does not support code lenses is not asked. Lenses a server leaves unresolved
---are resolved only on the lines in or near the window. Requests are debounced and go out on
---attach, BufEnter, InsertLeave, TextChanged and `workspace/codeLens/refresh`, never on a key
---typed in insert mode. `ui.lenses` and `:Java ui lenses` switch them.
---@brief ]]

local decor = require('java-tools.core.decor')
local draw = require('java-tools.core.lens.draw')

local M = {}

M.ns = vim.api.nvim_create_namespace('java-tools.lens')

M.DELAY = 150

---@class java-tools.lens.State
---@field lenses table<integer, lsp.CodeLens[]> Lenses by client id.
---@field rows table<integer, java-tools.lens.Item[]> What is drawn, by 0-based line.
---@field tried table<lsp.CodeLens, true> Lenses a resolve was sent for.
---@field gen integer Number of the last round of requests.
---@field timer uv.uv_timer_t
---@field full boolean A refresh is waiting, not only a resolve.

---@type table<integer, java-tools.lens.State>
local states = {}

---@param buf integer
---@return boolean
local function java(buf)
  return vim.api.nvim_buf_is_valid(buf) and vim.bo[buf].filetype == 'java'
end

---@param buf integer
---@return java-tools.lens.State
local function state(buf)
  states[buf] = states[buf]
    or {
      lenses = {},
      rows = {},
      tried = setmetatable({}, { __mode = 'k' }),
      gen = 0,
      timer = vim.uv.new_timer(),
      full = false,
    }

  return states[buf]
end

---The lenses drawn on a line.
---@param buf integer
---@param row integer 0-based
---@return java-tools.lens.Item[]
function M.items(buf, row)
  return states[buf] and states[buf].rows[row] or {}
end

---Removes the lenses of a buffer.
---@param buf integer
function M.clear(buf)
  if vim.api.nvim_buf_is_valid(buf) then
    vim.api.nvim_buf_clear_namespace(buf, M.ns, 0, -1)
  end

  if states[buf] then
    states[buf].rows = {}
  end
end

---Draws what the clients answered, one text per line.
---@param buf integer
local function render(buf)
  local s = states[buf]

  M.clear(buf)

  if not s or not decor.is('lenses') or not java(buf) then
    return
  end

  s.rows = draw.rows(s.lenses)

  for row, items in pairs(s.rows) do
    if row < vim.api.nvim_buf_line_count(buf) then
      vim.api.nvim_buf_set_extmark(buf, M.ns, row, 0, {
        virt_text = draw.chunks(items),
        virt_text_pos = 'eol',
        hl_mode = 'combine',
      })
    end
  end
end

---The lines of the windows of a buffer, with a window's height more on each side.
---@param buf integer
---@return integer|nil first, integer|nil last 0-based
local function near(buf)
  local first, last

  for _, win in ipairs(vim.fn.win_findbuf(buf)) do
    local info = vim.fn.getwininfo(win)[1]
    local margin = info.height
    first = math.min(first or math.huge, info.topline - 1 - margin)
    last = math.max(last or -math.huge, info.botline - 1 + margin)
  end

  return first, last
end

---Resolves the lenses in or near the window that have no command yet, then draws.
---@param buf integer
local function resolve(buf)
  local s = states[buf]
  local first, last = near(buf)

  render(buf)

  for client_id, list in pairs(first and s and s.lenses or {}) do
    local client = vim.lsp.get_client_by_id(client_id)
    local provider = client and client.server_capabilities.codeLensProvider

    for _, lens in ipairs(provider and provider.resolveProvider and list or {}) do
      local row = lens.range.start.line

      if not lens.command and not s.tried[lens] and row >= first and row <= last then
        s.tried[lens] = true

        client:request('codeLens/resolve', lens, function(err, result)
          if not err and result and result.command then
            lens.command = result.command
            render(buf)
          end
        end, buf)
      end
    end
  end
end

---Asks every client that supports code lenses.
---@param buf integer
local function request(buf)
  local s = state(buf)
  local clients = vim.lsp.get_clients { bufnr = buf, method = 'textDocument/codeLens' }
  local gen = s.gen + 1
  s.gen = gen

  for id in pairs(s.lenses) do
    if not vim.iter(clients):any(function(c)
      return c.id == id
    end) then
      s.lenses[id] = nil
    end
  end

  if #clients == 0 then
    render(buf)
  end

  for _, client in ipairs(clients) do
    local params = { textDocument = vim.lsp.util.make_text_document_params(buf) }

    client:request('textDocument/codeLens', params, function(err, result)
      if gen == s.gen and java(buf) then
        s.lenses[client.id] = not err and result or {}
        resolve(buf)
      end
    end, buf)
  end
end

---Does the work a moment after the last call.
---@param buf integer
---@param full boolean A new request, not only resolving what the window now shows.
local function later(buf, full)
  if not java(buf) or not decor.is('lenses') then
    return
  end

  local s = state(buf)
  s.full = s.full or full
  s.timer:stop()
  s.timer:start(M.DELAY, 0, function()
    vim.schedule(function()
      local all = s.full
      s.full = false

      if java(buf) and decor.is('lenses') then
        return all and request(buf) or resolve(buf)
      end
    end)
  end)
end

---Starts showing the lenses of a buffer.
---@param buf integer
function M.attach(buf)
  if java(buf) then
    require('java-tools.core.lens.click').map(buf)
    later(buf, true)
  end
end

---Brings every Java buffer in line with `ui.lenses`: lenses drawn, or taken away.
function M.sync()
  for _, buf in ipairs(vim.api.nvim_list_bufs()) do
    if vim.api.nvim_buf_is_loaded(buf) and java(buf) then
      if decor.is('lenses') then
        later(buf, true)
      else
        M.clear(buf)
      end
    end
  end
end

---Hooks the events that refresh lenses. Runs once.
function M.setup()
  local group = vim.api.nvim_create_augroup('java-tools.lens', { clear = true })

  vim.api.nvim_create_autocmd({ 'BufEnter', 'InsertLeave', 'TextChanged' }, {
    group = group,
    callback = function(args)
      later(args.buf, true)
    end,
  })

  vim.api.nvim_create_autocmd('WinScrolled', {
    group = group,
    callback = function()
      for _, win in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
        later(vim.api.nvim_win_get_buf(win), false)
      end
    end,
  })

  vim.api.nvim_create_autocmd({ 'BufWipeout', 'BufDelete' }, {
    group = group,
    callback = function(args)
      local s = states[args.buf]

      if s then
        s.timer:stop()
        s.timer:close()
        states[args.buf] = nil
      end
    end,
  })

  vim.lsp.handlers['workspace/codeLens/refresh'] = function(_, _, ctx)
    for buf in pairs(states) do
      if vim.lsp.buf_is_attached(buf, ctx.client_id) then
        later(buf, true)
      end
    end

    return vim.NIL
  end
end

return M
