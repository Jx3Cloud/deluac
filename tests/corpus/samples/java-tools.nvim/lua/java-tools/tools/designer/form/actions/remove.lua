---@mod java-tools.tools.designer.form.actions.remove Designer delete action
---
---@brief [[
---Deletes the attribute or relation under the cursor, and the other side of a
---relation when asked.
---@brief ]]

local apply = require('java-tools.tools.designer.form.apply')
local async = require('java-tools.core.async')
local render = require('java-tools.tools.designer.form.render')
local source = require('java-tools.tools.designer.source')
local ui = require('java-tools.core.ui')
local common = require('java-tools.tools.designer.form.actions.common')

local model = common.model
local changed = common.changed

local M = {}

---The other side of a bidirectional relation, when there is one.
---@param st java-tools.designer.State
---@param a java-tools.index.Attribute
---@return java-tools.index.Attribute|nil
local function other_side(st, a)
  local tent = model(st).entities[a.target]

  for _, b in ipairs(tent and tent.attributes or {}) do
    if b.kind == 'relation' and b.target == st.class and (b.mapped_by == a.name or a.mapped_by == b.name) then
      return b
    end
  end
end

---Deletes the attribute or relation under the cursor, and the other side when asked.
---@param st java-tools.designer.State
function M.delete_item(st)
  local it = render.item(st)

  if not it then
    return
  end

  async.run(function()
    local a = it.attr

    if not ui.confirm(('Delete %s.%s and its accessors?'):format(a.owner, a.name)) then
      return
    end

    -- Find the other side before this one is gone from the index.
    local other = it.kind == 'relation' and other_side(st, a) or nil

    local ok = apply.edit(a.path, function(text)
      return source.remove_field(text, a.owner, a.name)
    end)

    if not ok then
      return
    end

    if other and ui.confirm(('Also delete %s.%s, the other side?'):format(other.owner, other.name)) then
      apply.edit(other.path, function(text)
        return source.remove_field(text, other.owner, other.name)
      end)
    end

    changed(st)
  end)
end

return M
