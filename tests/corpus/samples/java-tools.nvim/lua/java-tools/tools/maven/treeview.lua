---@mod java-tools.tools.maven.treeview keyboard tree panel
---
---@brief [[
---A side panel that shows a tree and is driven by keys. The Maven and Gradle tool
---windows are built on it.
---
---Default keys:
---  <CR>, o, l   run the item, or open and close a group
---  h            close the group, or go to the parent
---  zo zc zR zM  open, close, open all, close all
---  <C-r>        refresh
---  ?            list the keys
---  q            close the panel
---Mouse: double-click acts like <CR>.
---@brief ]]

local M = {}

---@class java-tools.TreeNode
---@field label string
---@field icon? string
---@field hl? string Highlight group of the label.
---@field detail? string Dim text after the label.
---@field children? java-tools.TreeNode[]|fun(done: fun(children: java-tools.TreeNode[]))
---@field expanded? boolean
---@field action? fun(node: java-tools.TreeNode)
---@field data? any
---@field loading? boolean

---@class java-tools.TreeView
---@field buf integer
---@field win integer|nil
---@field title string
---@field roots java-tools.TreeNode[]
---@field header fun(): string[] Lines above the tree.
---@field keys { [1]: string, [2]: string, [3]: fun(node: java-tools.TreeNode|nil, view: java-tools.TreeView) }[]
---@field refresh fun(view: java-tools.TreeView)
---@field rows table<integer, { node: java-tools.TreeNode, parent: java-tools.TreeNode|nil }>

local ns = vim.api.nvim_create_namespace('java-tools.treeview')

local views = {} ---@type table<string, java-tools.TreeView>

---@param view java-tools.TreeView
local function render(view)
  if not vim.api.nvim_buf_is_valid(view.buf) then
    return
  end

  local lines = {}
  local marks = {}
  view.rows = {}

  for _, l in ipairs(view.header()) do
    table.insert(lines, l)
    table.insert(marks, { #lines - 1, 0, #l, 'Comment' })
  end

  local function walk(nodes, depth, parent)
    for _, node in ipairs(nodes) do
      local has_children = node.children ~= nil
      local arrow = has_children and (node.expanded and ' ' or ' ') or '  '
      local indent = string.rep('  ', depth)
      local icon = node.icon and (node.icon .. ' ') or ''
      local line = indent .. arrow .. icon .. node.label
      local label_start = #indent + #arrow + #icon

      table.insert(lines, line)
      view.rows[#lines] = { node = node, parent = parent }

      if node.hl then
        table.insert(marks, { #lines - 1, label_start, #line, node.hl })
      end

      if node.detail and node.detail ~= '' then
        table.insert(marks, { #lines - 1, -1, node.detail })
      end

      if node.expanded and type(node.children) == 'table' then
        walk(node.children, depth + 1, node)
      elseif node.expanded and node.loading then
        table.insert(lines, indent .. '    loading…')
        table.insert(marks, { #lines - 1, 0, #lines[#lines], 'Comment' })
      end
    end
  end

  walk(view.roots, 0, nil)

  vim.bo[view.buf].modifiable = true
  vim.api.nvim_buf_set_lines(view.buf, 0, -1, false, lines)
  vim.bo[view.buf].modifiable = false
  vim.api.nvim_buf_clear_namespace(view.buf, ns, 0, -1)

  for _, m in ipairs(marks) do
    if m[2] == -1 then
      vim.api.nvim_buf_set_extmark(view.buf, ns, m[1], 0, { virt_text = { { '  ' .. m[3], 'Comment' } } })
    else
      vim.api.nvim_buf_set_extmark(view.buf, ns, m[1], m[2], { end_col = m[3], hl_group = m[4] })
    end
  end
end

M.render = render

---The node under the cursor.
---@param view java-tools.TreeView
---@return java-tools.TreeNode|nil, java-tools.TreeNode|nil parent
function M.current(view)
  if not view.win or not vim.api.nvim_win_is_valid(view.win) then
    return nil
  end

  local row = vim.api.nvim_win_get_cursor(view.win)[1]
  local r = view.rows[row]

  if r then
    return r.node, r.parent
  end
end

---Opens a group, loading lazy children first.
---@param view java-tools.TreeView
---@param node java-tools.TreeNode
function M.expand(view, node)
  if type(node.children) == 'function' and not node.loading then
    local loader = node.children
    node.loading = true
    node.expanded = true
    render(view)

    loader(function(children)
      vim.schedule(function()
        node.loading = false
        node.children = children
        render(view)
      end)
    end)

    return
  end

  node.expanded = true
  render(view)
end

---@param view java-tools.TreeView
local function activate(view)
  local node = M.current(view)

  if not node then
    return
  end

  if node.children ~= nil then
    if node.expanded then
      node.expanded = false
      render(view)
    else
      M.expand(view, node)
    end
  elseif node.action then
    node.action(node)
  end
end

---@param view java-tools.TreeView
---@param open boolean
local function set_all(view, open)
  local function walk(nodes)
    for _, n in ipairs(nodes) do
      if type(n.children) == 'table' then
        n.expanded = open
        walk(n.children)
      end
    end
  end

  walk(view.roots)
  render(view)
end

---@param view java-tools.TreeView
local function help(view)
  local lines = {
    '<CR> o l  run, or open/close',
    'h         close / go to parent',
    'zo zc     open / close',
    'zR zM     open all / close all',
    '<C-r>     refresh',
    'q         close',
  }

  for _, k in ipairs(view.keys) do
    table.insert(lines, ('%-9s %s'):format(k[1], k[2]))
  end

  vim.notify(table.concat(lines, '\n'), vim.log.levels.INFO, { title = view.title .. ' keys' })
end

---Opens a panel, or focuses it when it is open.
---@param id string Unique per panel, like `maven:/path/to/root`.
---@param opts {
---  title: string,
---  roots: java-tools.TreeNode[],
---  header?: fun(): string[],
---  keys?: table,
---  refresh?: fun(view: java-tools.TreeView),
---  width?: integer
---}
---@return java-tools.TreeView
function M.open(id, opts)
  local view = views[id]

  if view and vim.api.nvim_buf_is_valid(view.buf) then
    local win = require('java-tools.core.util').wins_of(view.buf)[1]

    if win then
      vim.api.nvim_set_current_win(win)
      view.win = win
      return view
    end
  else
    local buf = vim.api.nvim_create_buf(false, true)
    vim.bo[buf].bufhidden = 'hide'
    vim.bo[buf].filetype = 'java-tools-panel'
    pcall(vim.api.nvim_buf_set_name, buf, 'java-tools://' .. id)

    view = {
      buf = buf,
      title = opts.title,
      roots = opts.roots,
      header = opts.header or function()
        return {}
      end,
      keys = opts.keys or {},
      refresh = opts.refresh or function() end,
      rows = {},
    }
    views[id] = view

    local function map(lhs, fn, desc)
      vim.keymap.set('n', lhs, fn, { buffer = buf, nowait = true, desc = desc })
    end

    map('<CR>', function()
      activate(view)
    end, 'Run or toggle')
    map('o', function()
      activate(view)
    end, 'Run or toggle')
    map('l', function()
      activate(view)
    end, 'Run or toggle')
    map('<2-LeftMouse>', function()
      activate(view)
    end, 'Run or toggle')
    map('h', function()
      local node, parent = M.current(view)

      if node and node.expanded then
        node.expanded = false
        render(view)
      elseif parent then
        for row, r in pairs(view.rows) do
          if r.node == parent then
            vim.api.nvim_win_set_cursor(0, { row, 0 })
          end
        end
      end
    end, 'Close or go to parent')
    map('zo', function()
      local node = M.current(view)

      if node and node.children then
        M.expand(view, node)
      end
    end, 'Open')
    map('zc', function()
      local node = M.current(view)

      if node then
        node.expanded = false
        render(view)
      end
    end, 'Close')
    map('zR', function()
      set_all(view, true)
    end, 'Open all')
    map('zM', function()
      set_all(view, false)
    end, 'Close all')
    map('<C-r>', function()
      view.refresh(view)
    end, 'Refresh')
    map('q', function()
      pcall(vim.api.nvim_win_close, 0, true)
    end, 'Close')
    map('?', function()
      help(view)
    end, 'Keys')

    for _, k in ipairs(view.keys) do
      map(k[1], function()
        k[3](M.current(view), view)
      end, k[2])
    end
  end

  vim.cmd(('topleft vertical %dsplit'):format(opts.width or 42))
  view.win = vim.api.nvim_get_current_win()
  vim.api.nvim_win_set_buf(view.win, view.buf)

  for opt, value in pairs {
    number = false,
    relativenumber = false,
    signcolumn = 'no',
    wrap = false,
    cursorline = true,
    winfixwidth = true,
    foldcolumn = '0',
  } do
    vim.wo[view.win][opt] = value
  end

  render(view)

  return view
end

return M
