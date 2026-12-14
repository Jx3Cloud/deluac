---@mod java-tools.tools.designer.form.actions what the designer keys do
---
---@brief [[
---What the keys of the entity designer do: add, edit, delete and jump to an attribute or
---relation. Each change rewrites the Java source and draws the designer again.
---@brief ]]

local render = require('java-tools.tools.designer.form.render')
local util = require('java-tools.core.util')

local M = {}

M.add_attribute = require('java-tools.tools.designer.form.actions.add').add_attribute
M.add_relation = require('java-tools.tools.designer.form.actions.add').add_relation
M.edit_item = require('java-tools.tools.designer.form.actions.edit').edit_item
M.toggle_unique = require('java-tools.tools.designer.form.actions.edit').toggle_unique
M.delete_item = require('java-tools.tools.designer.form.actions.remove').delete_item

---Jumps to the field under the cursor, in the window the designer was opened from.
---@param st java-tools.designer.State
function M.jump(st)
  local it = render.item(st)

  if not it then
    return
  end

  vim.cmd('wincmd p')
  util.jump(it.attr.path, it.attr.field.row, it.attr.field.col)
end

return M
