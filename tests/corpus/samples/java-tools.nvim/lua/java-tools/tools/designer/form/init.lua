---@mod java-tools.tools.designer.form the entity designer screen
---
---@brief [[
---A buffer that shows one entity: its table, its attributes and its relations. Keys
---change the Java source directly and the screen redraws from the project index.
---
---  a      add an attribute            r    add a relation
---  e      edit the item under the cursor
---  i      toggle unique on an attribute
---  dd     delete the item under the cursor (asks first)
---  <CR>   jump to the field in the source
---  R      redraw                      q    close          ?    keys
---
---Clicks work too: a double click jumps like <CR>.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

M.rebuild = require('java-tools.tools.designer.form.args').rebuild
M.apply = require('java-tools.tools.designer.form.apply').apply
M.render = require('java-tools.tools.designer.form.render').render

local states = {} ---@type table<integer, java-tools.designer.State>

local HELP = {
  'a      add an attribute',
  'r      add a relation (and the other side)',
  'e      edit the item under the cursor',
  'i      toggle unique on an attribute',
  'dd     delete the item under the cursor',
  '<CR>   jump to the field in the source',
  'R      redraw',
  'q      close',
}

---Focuses the designer of `class` when it is open. Returns whether it was.
---@param name string Buffer name.
---@return boolean
local function focus_existing(name)
  local buf = vim.fn.bufnr(name)

  if buf == -1 then
    return false
  end

  local win = states[buf] and vim.fn.bufwinid(buf) or -1

  if win ~= -1 then
    vim.api.nvim_set_current_win(win)
    M.render(states[buf])
    return true
  end

  pcall(vim.api.nvim_buf_delete, buf, { force = true })

  return false
end

---A scratch buffer in a split on the right, set up for the form.
---@param name string
---@return integer buf
local function new_window(name)
  vim.cmd('botright vertical 90new')

  local buf = vim.api.nvim_get_current_buf()
  vim.bo[buf].buftype = 'nofile'
  vim.bo[buf].bufhidden = 'wipe'
  vim.bo[buf].swapfile = false
  vim.bo[buf].filetype = 'java-tools-designer'
  pcall(vim.api.nvim_buf_set_name, buf, name)

  vim.wo.number = false
  vim.wo.relativenumber = false
  vim.wo.signcolumn = 'no'
  vim.wo.wrap = false
  vim.wo.cursorline = true

  return buf
end

---@param st java-tools.designer.State
local function set_keys(st)
  local actions = require('java-tools.tools.designer.form.actions')

  local function map(lhs, fn, desc)
    vim.keymap.set('n', lhs, function()
      fn(st)
    end, { buffer = st.buf, nowait = true, desc = desc })
  end

  map('a', actions.add_attribute, 'Add an attribute')
  map('r', actions.add_relation, 'Add a relation')
  map('e', actions.edit_item, 'Edit the item')
  map('i', actions.toggle_unique, 'Toggle unique')
  map('dd', actions.delete_item, 'Delete the item')
  map('<CR>', actions.jump, 'Jump to the source')
  map('<2-LeftMouse>', actions.jump, 'Jump to the source')
  map('R', M.render, 'Redraw')

  map('q', function()
    vim.cmd('close')
  end, 'Close')

  map('?', function()
    util.notify(table.concat(HELP, '\n'))
  end, 'Keys')
end

---Opens the designer for an entity class.
---@param root string
---@param class string
function M.open(root, class)
  local name = 'java-tools://designer/' .. class

  if focus_existing(name) then
    return
  end

  local buf = new_window(name)
  local st = { root = root, class = class, buf = buf, rows = {} }
  states[buf] = st
  set_keys(st)

  vim.api.nvim_create_autocmd('BufWipeout', {
    buffer = buf,
    once = true,
    callback = function()
      states[buf] = nil
    end,
  })

  -- Redraw when the index sees a change, like an edit made in the source by hand.
  vim.api.nvim_create_autocmd('User', {
    pattern = 'JavaToolsIndex',
    callback = function()
      if not states[buf] then
        return true
      end

      M.render(st)
    end,
  })

  M.render(st)
  vim.api.nvim_win_set_cursor(0, { math.min(6, vim.api.nvim_buf_line_count(buf)), 0 })
end

return M
