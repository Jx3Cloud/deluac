---@mod java-tools.decor the decorations of Java buffers and their switch
---
---@brief [[
---The decorations the plugin and its servers draw inside Java buffers, each with a switch:
---
---  `lenses`        code lenses, drawn by `java-tools.lens` at the end of their line
---  `inlay_hints`   LSP inlay hints
---  `inline_hints`  the end-of-line text of the plugin's own HINT diagnostics. The diagnostics
---                  stay in the signs, the float and the quickfix list
---
---The state starts from `ui` in the config. Switching changes every Java buffer at once, and
---buffers opened later follow it. All of them use the `JavaToolsLens` highlight group, linked
---to `LspCodeLens` unless you set it.
---@brief ]]

local config = require('java-tools.config.internal')

local M = {}

---The highlight group of every inline decoration.
M.HL = 'JavaToolsLens'

---@alias java-tools.decor.Kind 'lenses'|'inlay_hints'|'inline_hints'

---@type java-tools.decor.Kind[]
M.KINDS = { 'lenses', 'inlay_hints', 'inline_hints' }

---@type table<java-tools.decor.Kind, boolean>
M.state = {}

---@type table<integer, true> Diagnostic namespaces of the plugin's server.
local namespaces = {}

local function define_hl()
  vim.api.nvim_set_hl(0, M.HL, { link = 'LspCodeLens', default = true })
end

---Java buffers that are loaded.
---@return integer[]
local function java_buffers()
  return vim.tbl_filter(function(buf)
    return vim.api.nvim_buf_is_loaded(buf) and vim.bo[buf].filetype == 'java'
  end, vim.api.nvim_list_bufs())
end

---@param kind java-tools.decor.Kind
---@return boolean
function M.is(kind)
  return M.state[kind] ~= false
end

---The `virtual_text` option of the plugin's diagnostics: the user's own, without the hints
---while inline hints are off.
---@param ns integer
---@param buf integer
---@return table|boolean
local function virtual_text(ns, buf)
  local base = vim.diagnostic.config().virtual_text

  if type(base) == 'function' then
    base = base(ns, buf)
  end

  if M.is('inline_hints') or not base then
    return base
  end

  base = base == true and {} or vim.deepcopy(base)
  local severity = base.severity

  if severity == nil then
    base.severity = { min = vim.diagnostic.severity.WARN }
  elseif type(severity) == 'table' and severity.min then
    severity.min = math.min(severity.min, vim.diagnostic.severity.WARN)
  end

  return base
end

---Shows the diagnostics of the plugin's server again, with or without their hint text.
local function redraw_diagnostics()
  for ns in pairs(namespaces) do
    for _, buf in ipairs(vim.api.nvim_list_bufs()) do
      if vim.api.nvim_buf_is_loaded(buf) then
        vim.diagnostic.show(ns, buf)
      end
    end
  end
end

---Makes a client's decorations follow the state.
---@param client vim.lsp.Client
---@param buf integer
function M.attach(client, buf)
  local ns = client.name == 'java-tools' and vim.lsp.diagnostic.get_namespace(client.id, false)

  if ns and not namespaces[ns] then
    namespaces[ns] = true
    vim.diagnostic.config({ virtual_text = virtual_text }, ns)
  end

  if vim.bo[buf].filetype ~= 'java' then
    return
  end

  vim.lsp.inlay_hint.enable(M.is('inlay_hints'), { bufnr = buf })
  require('java-tools.core.lens').attach(buf)
end

---@param kind java-tools.decor.Kind
local function apply(kind)
  if kind == 'lenses' then
    require('java-tools.core.lens').sync()
  elseif kind == 'inlay_hints' then
    for _, buf in ipairs(java_buffers()) do
      vim.lsp.inlay_hint.enable(M.is(kind), { bufnr = buf })
    end
  else
    redraw_diagnostics()
  end
end

---Switches one kind on or off.
---@param kind java-tools.decor.Kind
---@param on boolean
function M.set(kind, on)
  M.state[kind] = on
  apply(kind)
end

---Switches one kind to the opposite.
---@param kind java-tools.decor.Kind
---@return boolean on
function M.toggle(kind)
  M.set(kind, not M.is(kind))

  return M.is(kind)
end

---Switches every kind. With no argument they all go off when any is on, else all on.
---@param on? boolean
---@return boolean on
function M.all(on)
  if on == nil then
    on = not vim.iter(M.KINDS):any(M.is)
  end

  for _, kind in ipairs(M.KINDS) do
    M.set(kind, on)
  end

  return on
end

---Starts following the config and the buffers of the session. Runs once.
function M.setup()
  M.state = vim.deepcopy(config.ui)
  define_hl()

  local group = vim.api.nvim_create_augroup('java-tools.decor', { clear = true })

  vim.api.nvim_create_autocmd('ColorScheme', { group = group, callback = define_hl })
  vim.api.nvim_create_autocmd('LspAttach', {
    group = group,
    callback = function(args)
      local client = vim.lsp.get_client_by_id(args.data.client_id)

      if client then
        M.attach(client, args.buf)
      end
    end,
  })

  for _, client in ipairs(vim.lsp.get_clients()) do
    for buf in pairs(client.attached_buffers) do
      M.attach(client, buf)
    end
  end
end

define_hl()

return M
