---@mod java-tools.java.panel tree panels
---
---@brief [[
---A side panel that shows a tree and is driven by keys:
---
---  <CR>  open the item, or fold a branch     o   same
---  l     unfold        h   fold, or go to the parent
---  zR    unfold all    zM  fold all
---  R     refresh       ?   keys of this panel       q   close
---
---Panels add their own keys, listed under `?`. Clicks work too: a double click acts
---like <CR>.
---@brief ]]

local M = {}

local ns = vim.api.nvim_create_namespace('java-tools.panel')

---@class java-tools.panel.Node
---@field text string
---@field hl? string
---@field detail? string Dimmed text after the label.
---@field children? java-tools.panel.Node[]
---@field open? boolean
---@field action? fun(node: java-tools.panel.Node) What <CR> does on a leaf.
---@field data? any

---@class java-tools.panel.Opts
---@field name string Buffer name, like `java-tools://entities`.
---@field title string
---@field build fun(): java-tools.panel.Node[]
---@field keys? { [1]: string, [2]: string, [3]: fun(node: java-tools.panel.Node|nil) }[] lhs, description, handler
---@field width? integer
---@field position? 'left'|'right'

---Opens a panel, or focuses it when it is already open.
---@param opts java-tools.panel.Opts
---@return integer buf
function M.open(opts)
  local existing = vim.fn.bufnr(opts.name)

  if existing ~= -1 then
    for _, win in ipairs(vim.api.nvim_list_wins()) do
      if vim.api.nvim_win_get_buf(win) == existing then
        vim.api.nvim_set_current_win(win)
        vim.b[existing].java_tools_refresh()
        return existing
      end
    end

    pcall(vim.api.nvim_buf_delete, existing, { force = true })
  end

  local source_win = vim.api.nvim_get_current_win()
  vim.cmd((opts.position == 'left' and 'topleft' or 'botright') .. ' vertical ' .. (opts.width or 50) .. 'new')
  local win = vim.api.nvim_get_current_win()
  local buf = vim.api.nvim_get_current_buf()
  vim.bo[buf].buftype = 'nofile'
  vim.bo[buf].bufhidden = 'wipe'
  vim.bo[buf].swapfile = false
  vim.bo[buf].filetype = 'java-tools-panel'
  pcall(vim.api.nvim_buf_set_name, buf, opts.name)
  vim.wo[win].number = false
  vim.wo[win].relativenumber = false
  vim.wo[win].signcolumn = 'no'
  vim.wo[win].wrap = false
  vim.wo[win].cursorline = true
  vim.wo[win].winfixwidth = true

  local roots = {}
  local rows = {} ---@type { node: java-tools.panel.Node, depth: integer, parent?: java-tools.panel.Node }[]
  local open_state = {} ---@type table<string, boolean>

  local function key_of(node, parent)
    return (parent and parent.text or '') .. '\0' .. node.text
  end

  local function render()
    local lines = { ' ' .. opts.title .. '   ? for keys', '' }
    local marks = {}
    rows = {}

    local function walk(nodes, depth, parent)
      for _, node in ipairs(nodes) do
        local key = key_of(node, parent)

        if open_state[key] ~= nil then
          node.open = open_state[key]
        end

        local has = node.children and #node.children > 0
        local icon = has and (node.open and ' ' or ' ') or '  '
        local line = string.rep('  ', depth) .. icon .. node.text
        local text_start = #line - #node.text

        if node.detail then
          line = line .. '  ' .. node.detail
        end

        lines[#lines + 1] = line
        rows[#lines] = { node = node, depth = depth, parent = parent }
        marks[#marks + 1] = { #lines - 1, text_start, text_start + #node.text, node.hl or 'Normal' }

        if node.detail then
          marks[#marks + 1] = { #lines - 1, text_start + #node.text + 2, #line, 'Comment' }
        end

        if has and node.open then
          walk(node.children, depth + 1, node)
        end
      end
    end

    walk(roots, 0, nil)

    if #roots == 0 then
      lines[#lines + 1] = '  (nothing found)'
    end

    vim.bo[buf].modifiable = true
    vim.api.nvim_buf_set_lines(buf, 0, -1, false, lines)
    vim.bo[buf].modifiable = false
    vim.api.nvim_buf_clear_namespace(buf, ns, 0, -1)
    vim.api.nvim_buf_set_extmark(buf, ns, 0, 0, { end_col = #lines[1], hl_group = 'Title' })

    for _, mk in ipairs(marks) do
      pcall(vim.api.nvim_buf_set_extmark, buf, ns, mk[1], mk[2], { end_col = mk[3], hl_group = mk[4] })
    end
  end

  local function refresh()
    local ok, res = pcall(opts.build)
    roots = ok and res or {}

    if not ok then
      vim.notify('java-tools: ' .. tostring(res), vim.log.levels.ERROR)
    end

    render()
  end

  vim.b[buf].java_tools_refresh = refresh

  local function current()
    local row = vim.api.nvim_win_get_cursor(0)[1]
    return rows[row], row
  end

  local function set_open(entry, value)
    entry.node.open = value
    open_state[key_of(entry.node, entry.parent)] = value
  end

  local function activate()
    local entry = current()

    if not entry then
      return
    end

    if entry.node.children and #entry.node.children > 0 and not entry.node.action then
      set_open(entry, not entry.node.open)
      render()
    elseif entry.node.action then
      if vim.api.nvim_win_is_valid(source_win) then
        vim.api.nvim_set_current_win(source_win)
      else
        vim.cmd('wincmd p')
      end

      entry.node.action(entry.node)
    end
  end

  local function map(lhs, fn, desc)
    vim.keymap.set('n', lhs, fn, { buffer = buf, nowait = true, desc = desc })
  end

  local help = {
    { '<CR> o', 'open, or fold a branch' },
    { 'l / h', 'unfold / fold' },
    { 'zR / zM', 'unfold all / fold all' },
    { 'R', 'refresh' },
    { 'q', 'close' },
  }

  map('<CR>', activate, 'Open')
  map('o', activate, 'Open')
  map('<2-LeftMouse>', activate, 'Open')
  map('l', function()
    local entry = current()

    if entry and entry.node.children and #entry.node.children > 0 then
      set_open(entry, true)
      render()
    end
  end, 'Unfold')
  map('h', function()
    local entry, row = current()

    if not entry then
      return
    end

    if entry.node.children and entry.node.open then
      set_open(entry, false)
      render()
    elseif entry.parent then
      for r = row - 1, 1, -1 do
        if rows[r] and rows[r].node == entry.parent then
          vim.api.nvim_win_set_cursor(0, { r, 0 })
          break
        end
      end
    end
  end, 'Fold')
  map('zR', function()
    local function all(nodes, parent)
      for _, n in ipairs(nodes) do
        n.open = true
        open_state[key_of(n, parent)] = true
        all(n.children or {}, n)
      end
    end

    all(roots, nil)
    render()
  end, 'Unfold all')
  map('zM', function()
    open_state = {}

    local function all(nodes)
      for _, n in ipairs(nodes) do
        n.open = false
        all(n.children or {})
      end
    end

    all(roots)
    render()
  end, 'Fold all')
  map('R', refresh, 'Refresh')
  map('q', '<cmd>close<cr>', 'Close')

  for _, k in ipairs(opts.keys or {}) do
    map(k[1], function()
      local entry = current()
      k[3](entry and entry.node)
    end, k[2])
    help[#help + 1] = { k[1], k[2] }
  end

  map('?', function()
    local lines = {}

    for _, h in ipairs(help) do
      lines[#lines + 1] = ('  %-10s %s'):format(h[1], h[2])
    end

    vim.lsp.util.open_floating_preview(lines, 'text', { border = 'rounded', title = ' ' .. opts.title .. ' keys ' })
  end, 'Keys')

  refresh()
  pcall(vim.api.nvim_win_set_cursor, win, { 3, 0 })

  return buf
end

return M
