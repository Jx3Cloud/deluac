---@mod java-tools.tools.spring.actuator.panel.state Actuator panel state
---
---@brief [[
---The state of the panel buffer and what every view needs to show itself: finding
---the window, drawing lines with highlights under the header, and the filter.
---@brief ]]

local M = {}

local ns = vim.api.nvim_create_namespace('java-tools.actuator')
local VIEWS = { 'metrics', 'health', 'env', 'beans', 'mappings', 'loggers' }

---@class java-tools.actuator.State
local state = {
  buf = nil, ---@type integer|nil
  port = nil, ---@type integer|nil
  view = 'metrics',
  filter = nil, ---@type string|nil
  timer = nil, ---@type uv.uv_timer_t|nil
  rows = {}, ---@type table<integer, any>
  last_error = nil, ---@type string|nil
  history = {}, ---@type table<string, number[]>
}

local function win()
  if not state.buf or not vim.api.nvim_buf_is_valid(state.buf) then
    return nil
  end

  for _, w in ipairs(vim.api.nvim_tabpage_list_wins(0)) do
    if vim.api.nvim_win_get_buf(w) == state.buf then
      return w
    end
  end
end

---@param lines string[]
---@param hls? { [1]: integer, [2]: integer, [3]: integer, [4]: string }[]
local function draw(lines, hls)
  if not state.buf or not vim.api.nvim_buf_is_valid(state.buf) then
    return
  end

  local tabs = {}

  for i, v in ipairs(VIEWS) do
    table.insert(tabs, (v == state.view and '[%d %s]' or ' %d %s '):format(i, v))
  end

  local head = { ('localhost:%s  %s'):format(state.port or '?', table.concat(tabs, ' ')), '' }

  if state.filter then
    head[2] = 'filter: ' .. state.filter
  end

  -- The panel is often narrow, so a long hint wraps instead of running off the edge.
  local error_rows = {}

  if state.last_error then
    local panel_win = vim.fn.bufwinid(state.buf)
    local width = math.max(30, (panel_win ~= -1 and vim.api.nvim_win_get_width(panel_win) or 80) - 2)
    local line = ''

    for word in state.last_error:gmatch('%S+') do
      if line ~= '' and #line + 1 + #word > width then
        table.insert(head, line)
        table.insert(error_rows, #head - 1)
        line = word
      else
        line = line == '' and word or (line .. ' ' .. word)
      end
    end

    table.insert(head, line)
    table.insert(error_rows, #head - 1)
  end

  local all = vim.list_extend(head, lines)

  vim.bo[state.buf].modifiable = true
  vim.api.nvim_buf_set_lines(state.buf, 0, -1, false, all)
  vim.bo[state.buf].modifiable = false
  vim.api.nvim_buf_clear_namespace(state.buf, ns, 0, -1)
  vim.api.nvim_buf_set_extmark(state.buf, ns, 0, 0, { end_col = #all[1], hl_group = 'Title' })

  for _, row in ipairs(error_rows) do
    vim.api.nvim_buf_set_extmark(state.buf, ns, row, 0, { end_col = #all[row + 1], hl_group = 'DiagnosticError' })
  end

  for _, h in ipairs(hls or {}) do
    pcall(vim.api.nvim_buf_set_extmark, state.buf, ns, h[1] + #head, h[2], { end_col = h[3], hl_group = h[4] })
  end
end

---@param text string
---@return boolean
local function keep(text)
  return not state.filter or text:lower():find(state.filter:lower(), 1, true) ~= nil
end

M.state = state
M.VIEWS = VIEWS
M.win = win
M.draw = draw
M.keep = keep

return M
