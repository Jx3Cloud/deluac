---@mod java-tools.tools.designer.form.actions.add Designer add actions
---
---@brief [[
---Adds an attribute to the entity, or a relation to another entity with its other side.
---@brief ]]

local apply = require('java-tools.tools.designer.form.apply')
local async = require('java-tools.core.async')
local relations = require('java-tools.tools.designer.form.relations')
local source = require('java-tools.tools.designer.source')
local types = require('java-tools.tools.designer.form.types')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')
local common = require('java-tools.tools.designer.form.actions.common')

local model = common.model
local jpa_of = common.jpa_of
local changed = common.changed
local ask_column = common.ask_column

local M = {}

---Adds an attribute.
---@param st java-tools.designer.State
function M.add_attribute(st)
  async.run(function()
    local m = model(st)
    local ent = m.entities[st.class]

    if not ent then
      return
    end

    local name = ui.input('Attribute name')

    if not types.valid_name(name) then
      return
    end

    local pick = ui.pick_one(types.choices(m), 'Type of ' .. name, function(c)
      return c.label .. (c.kind ~= 'java' and ('  (' .. c.kind .. ')') or '')
    end)

    if not pick then
      return
    end

    local jpa = jpa_of(ent.path)
    local annotations, imports = {}, types.imports(m, pick.label)

    if pick.kind == 'embeddable' then
      annotations[1] = '@Embedded'
      imports[#imports + 1] = jpa .. '.Embedded'
    else
      local col = ask_column(name, pick.label)

      if not col then
        return
      end

      if pick.kind == 'enum' then
        annotations[#annotations + 1] = '@Enumerated(EnumType.STRING)'
        vim.list_extend(imports, { jpa .. '.Enumerated', jpa .. '.EnumType' })
      end

      annotations[#annotations + 1] = source.annotation('Column', {
        { 'name', '"' .. types.column(name) .. '"' },
        { 'nullable', not col.nullable and 'false' or nil },
        { 'unique', col.unique and 'true' or nil },
        { 'length', col.length and col.length ~= '255' and col.length or nil },
      })
      imports[#imports + 1] = jpa .. '.Column'
    end

    local ok = apply.edit(ent.path, function(text)
      return source.add_field(text, ent.class, {
        name = name,
        type = pick.label,
        annotations = annotations,
        imports = imports,
      })
    end)

    if ok then
      changed(st)
    end
  end)
end

---Adds a relation, and the other side in the target when asked.
---@param st java-tools.designer.State
function M.add_relation(st)
  async.run(function()
    local m = model(st)
    local ent = m.entities[st.class]

    if not ent then
      return
    end

    local kind = ui.pick_one(types.RELATIONS, 'Relation from ' .. ent.class)

    if not kind then
      return
    end

    local targets = {}

    for cname, e in pairs(m.entities) do
      if e.kind == 'entity' then
        targets[#targets + 1] = cname
      end
    end

    table.sort(targets)

    local target = ui.pick_one(targets, kind .. ' to')

    if not target then
      return
    end

    local tent = m.entities[target]

    local to_many = kind == 'OneToMany' or kind == 'ManyToMany'
    local default = util.lower_first(target)
    local name = ui.input('Field name in ' .. ent.class, to_many and types.plural(default) or default)

    if not types.valid_name(name) then
      return
    end

    local back_many = kind == 'ManyToOne' or kind == 'ManyToMany'
    local back_default = util.lower_first(ent.class)
    local back_name = back_many and types.plural(back_default) or back_default
    local inverse = ui.confirm(('Add the other side in %s (%s)?'):format(target, back_name))

    local this, back = relations.sides(kind, ent.class, target, name, back_name, jpa_of(ent.path))
    vim.list_extend(this.imports, types.imports(m, target))

    if kind == 'OneToMany' and not inverse then
      relations.unidirectional(this, back_name, jpa_of(ent.path))
    end

    local ok = apply.edit(ent.path, function(text)
      return source.add_field(text, ent.class, this)
    end)

    if ok and inverse then
      -- The target may import from javax while this file uses jakarta.
      local tjpa = jpa_of(tent.path)

      back.imports = vim.tbl_map(function(q)
        return (q:gsub('^jakarta%.persistence', tjpa))
      end, back.imports)
      vim.list_extend(back.imports, types.imports(m, ent.class))

      apply.edit(tent.path, function(text)
        return source.add_field(text, tent.class, back)
      end)
    end

    if ok then
      changed(st)
    end
  end)
end

return M
