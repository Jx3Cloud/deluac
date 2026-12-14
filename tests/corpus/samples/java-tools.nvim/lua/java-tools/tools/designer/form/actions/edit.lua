---@mod java-tools.tools.designer.form.actions.edit Designer edit actions
---
---@brief [[
---Edits the attribute or relation under the cursor: column options, fetch and cascade,
---and the unique flag.
---@brief ]]

local apply = require('java-tools.tools.designer.form.apply')
local args = require('java-tools.tools.designer.form.args')
local async = require('java-tools.core.async')
local render = require('java-tools.tools.designer.form.render')
local scanner = require('java-tools.java.scanner')
local source = require('java-tools.tools.designer.source')
local types = require('java-tools.tools.designer.form.types')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')
local common = require('java-tools.tools.designer.form.actions.common')

local jpa_of = common.jpa_of
local field_of = common.field_of
local changed = common.changed
local ask_column = common.ask_column

local M = {}

---Asks for new fetch and cascade values of a relation and rewrites its annotation.
---@param st java-tools.designer.State
---@param a java-tools.index.Attribute
---@param field java-tools.java.Field
---@param text string
local function edit_relation(st, a, field, text)
  local fetch = ui.pick_one({ 'keep', 'LAZY', 'EAGER', 'default' }, 'Fetch for ' .. a.name)

  if not fetch then
    return
  end

  local cascades = { 'keep', 'none', 'ALL', 'PERSIST, MERGE', 'PERSIST', 'MERGE', 'REMOVE' }
  local cascade = ui.pick_one(cascades, 'Cascade for ' .. a.name)

  if not cascade then
    return
  end

  local jpa = jpa_of(a.path)
  local changes, imports = {}, {}

  if fetch == 'default' then
    changes.fetch = ''
  elseif fetch ~= 'keep' then
    changes.fetch = 'FetchType.' .. fetch
    imports[#imports + 1] = jpa .. '.FetchType'
  end

  if cascade == 'none' then
    changes.cascade = ''
  elseif cascade ~= 'keep' then
    local parts = vim.tbl_map(function(c)
      return 'CascadeType.' .. vim.trim(c)
    end, vim.split(cascade, ','))

    changes.cascade = #parts == 1 and parts[1] or ('{' .. table.concat(parts, ', ') .. '}')
    imports[#imports + 1] = jpa .. '.CascadeType'
  end

  local new = args.rebuild(scanner.find(field.annotations, a.relation), a.relation, changes, text)

  local ok = apply.edit(a.path, function(tx)
    return source.set_annotation(tx, a.owner, a.name, a.relation, new, imports)
  end)

  if ok then
    changed(st)
  end
end

---Asks for the column name and options of an attribute and rewrites its @Column.
---@param st java-tools.designer.State
---@param a java-tools.index.Attribute
---@param field java-tools.java.Field
---@param text string
local function edit_attribute(st, a, field, text)
  local column = ui.input('Column name', a.column or types.column(a.name))

  if not column then
    return
  end

  local col = ask_column(a.name, a.type, a)

  if not col then
    return
  end

  local length = col.length or ''

  local new = args.rebuild(scanner.find(field.annotations, 'Column'), 'Column', {
    name = '"' .. column .. '"',
    nullable = col.nullable and '' or 'false',
    unique = col.unique and 'true' or '',
    length = (length ~= '' and length ~= '255') and length or '',
  }, text)

  local ok = apply.edit(a.path, function(tx)
    return source.set_annotation(tx, a.owner, a.name, 'Column', new, { jpa_of(a.path) .. '.Column' })
  end)

  if ok then
    changed(st)
  end
end

---Edits the attribute or relation under the cursor.
---@param st java-tools.designer.State
function M.edit_item(st)
  local it = render.item(st)

  if not it then
    return
  end

  async.run(function()
    local field, text = field_of(it.attr)

    if not field then
      util.error('Field ' .. it.attr.name .. ' not found in ' .. it.attr.path)
      return
    end

    if it.kind == 'relation' then
      edit_relation(st, it.attr, field, text)
    else
      edit_attribute(st, it.attr, field, text)
    end
  end)
end

---Toggles unique on the attribute under the cursor.
---@param st java-tools.designer.State
function M.toggle_unique(st)
  local it = render.item(st)

  if not it or it.kind ~= 'attr' then
    util.warn('Put the cursor on an attribute')
    return
  end

  local a = it.attr
  local field, text = field_of(a)

  if not field then
    return
  end

  local col = scanner.find(field.annotations, 'Column')
  local new = args.rebuild(col, 'Column', { unique = a.unique and '' or 'true' }, text)

  local ok = apply.edit(a.path, function(tx)
    return source.set_annotation(tx, a.owner, a.name, 'Column', new, { jpa_of(a.path) .. '.Column' })
  end)

  if ok then
    render.render(st)
  end
end

return M
