---@mod java-tools.tools.debug.session the debug session
---
---@brief [[
---What the debug keys do once nvim-dap is there: breakpoints, stepping, running to the
---cursor, evaluating an expression, the debug UI and ending the session. Values show in
---nvim-dap-ui and nvim-dap-virtual-text when they are installed. Without nvim-dap-ui the
---scopes open in a sidebar of nvim-dap's own widgets when the program stops, and close
---when it ends.
---@brief ]]

local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

local LISTENER = 'java-tools.debug.ui'

---nvim-dap, or nil with a note on how to get it.
---@return table|nil
function M.dap()
  local ok, dap = pcall(require, 'dap')

  if not ok then
    util.warn('Debugging needs nvim-dap. Install mfussenegger/nvim-dap.')

    return nil
  end

  return dap
end

---nvim-dap, only while a session runs. Says so otherwise.
---@return table|nil
local function running()
  local dap = M.dap()

  if dap and not dap.session() then
    util.warn('No debug session. Debug a main with the Debug lens or :Java run play_debug.')

    return nil
  end

  return dap
end

---@return boolean
function M.active()
  local ok, dap = pcall(require, 'dap')

  return ok and dap.session() ~= nil
end

function M.toggle_breakpoint()
  local dap = M.dap()

  if dap then
    dap.toggle_breakpoint()
  end
end

---Breakpoint that stops only when an expression is true.
function M.conditional_breakpoint()
  local dap = M.dap()

  if dap then
    ui.prompt({ prompt = 'Stop when ' }, function(condition)
      if condition and condition ~= '' then
        dap.set_breakpoint(condition)
      end
    end)
  end
end

---Breakpoint that prints a message instead of stopping. `{name}` shows a value.
function M.logpoint()
  local dap = M.dap()

  if dap then
    ui.prompt({ prompt = 'Log message ' }, function(message)
      if message and message ~= '' then
        dap.set_breakpoint(nil, nil, message)
      end
    end)
  end
end

---Calls a nvim-dap function of a running session.
---@param name string
---@return fun()
local function step(name)
  return function()
    local dap = running()

    if dap then
      dap[name]()
    end
  end
end

M.continue = step('continue')
M.step_over = step('step_over')
M.step_into = step('step_into')
M.step_out = step('step_out')
M.run_to_cursor = step('run_to_cursor')

---The text of the visual selection.
---@return string
local function selection()
  local mode = vim.api.nvim_get_mode().mode

  return table.concat(vim.fn.getregion(vim.fn.getpos('v'), vim.fn.getpos('.'), { type = mode }), '\n')
end

---Shows the value of the word under the cursor, or of the selection.
---@param opts? { range: integer }
function M.evaluate(opts)
  if not running() then
    return
  end

  local expr = opts and opts.range > 0 and selection() or nil
  local ok, dapui = pcall(require, 'dapui')

  if ok then
    dapui.eval(expr)
  else
    require('dap.ui.widgets').hover(expr)
  end
end

---Opens or closes the debug UI: nvim-dap-ui, else the scopes in a sidebar.
function M.toggle_ui()
  local dap = M.dap()

  if not dap then
    return
  end

  local ok, dapui = pcall(require, 'dapui')

  if ok then
    dapui.toggle()
  elseif M.sidebar then
    M.close_sidebar()
  else
    M.open_sidebar()
  end
end

function M.terminate()
  local dap = running()

  if dap then
    dap.terminate()
  end
end

---The sidebar of scopes, nvim-dap's own widget.
function M.open_sidebar()
  local widgets = require('dap.ui.widgets')
  local win = vim.api.nvim_get_current_win()

  M.sidebar = widgets.sidebar(widgets.scopes, { width = 48 }, 'botright 48vsplit')
  M.sidebar.open()

  if vim.api.nvim_win_is_valid(win) then
    vim.api.nvim_set_current_win(win)
  end
end

function M.close_sidebar()
  if M.sidebar then
    M.sidebar.close()
    M.sidebar = nil
  end
end

---Opens nvim-dap-ui, setting it up with its defaults when nobody did.
---@param dapui table
local function open_dapui(dapui)
  if not pcall(dapui.open) then
    dapui.setup()
    pcall(dapui.open)
  end
end

---Shows the values of a stopped program: nvim-dap-ui when it is installed, else the scopes.
---Closes them when the session ends. nvim-dap-virtual-text is set up with its defaults
---when it is installed and nobody did.
function M.watch()
  local dap = M.dap()

  if not dap then
    return
  end

  local has_text, virtual = pcall(require, 'nvim-dap-virtual-text')

  if has_text and not dap.listeners.before.event_stopped['nvim-dap-virtual-text'] then
    virtual.setup()
  end

  dap.listeners.after.event_initialized[LISTENER] = function()
    local has_ui, dapui = pcall(require, 'dapui')

    if has_ui then
      open_dapui(dapui)
    elseif not M.sidebar then
      M.open_sidebar()
    end
  end

  local function close()
    local has_ui, dapui = pcall(require, 'dapui')

    if has_ui then
      pcall(dapui.close)
    else
      M.close_sidebar()
    end

    -- Values of the last stop would stay in the code after the program ends.
    pcall(function()
      require('nvim-dap-virtual-text.virtual_text').clear_virtual_text()
    end)
  end

  dap.listeners.before.event_terminated[LISTENER] = close
  dap.listeners.before.event_exited[LISTENER] = close
end

return M
