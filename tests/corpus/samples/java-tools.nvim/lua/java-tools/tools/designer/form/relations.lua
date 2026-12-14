---@mod java-tools.tools.designer.form.relations relation fields
---
---@brief [[
---The fields a relation needs on each side: annotations, type, initializer and imports.
---Owning sides of to-one relations are lazy and get a join column. Many-to-many uses a
---join table named after both entities.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---@class java-tools.designer.Side
---@field name string
---@field type string
---@field annotations string[]
---@field imports string[]
---@field init? string

---@param name string
---@return string
local function join_column(name)
  return ('@JoinColumn(name = "%s_id")'):format(util.snake(name))
end

---Both sides of a relation from `owner` to `target`.
---@param kind 'ManyToOne'|'OneToMany'|'OneToOne'|'ManyToMany'
---@param owner string Entity class that gets the field.
---@param target string Target entity class.
---@param name string Field name in `owner`.
---@param back_name string Field name in `target`, for the other side.
---@param jpa string jakarta.persistence or javax.persistence
---@return java-tools.designer.Side this, java-tools.designer.Side back
function M.sides(kind, owner, target, name, back_name, jpa)
  local function imports(...)
    local list = {}

    for _, n in ipairs { ... } do
      list[#list + 1] = n:find('%.') and n or (jpa .. '.' .. n)
    end

    return list
  end

  if kind == 'ManyToOne' then
    return {
      name = name,
      type = target,
      annotations = { '@ManyToOne(fetch = FetchType.LAZY)', join_column(name) },
      imports = imports('ManyToOne', 'FetchType', 'JoinColumn'),
    }, {
      name = back_name,
      type = ('List<%s>'):format(owner),
      init = 'new ArrayList<>()',
      annotations = { ('@OneToMany(mappedBy = "%s")'):format(name) },
      imports = imports('OneToMany', 'java.util.List', 'java.util.ArrayList'),
    }
  end

  if kind == 'OneToMany' then
    return {
      name = name,
      type = ('List<%s>'):format(target),
      init = 'new ArrayList<>()',
      annotations = { ('@OneToMany(mappedBy = "%s")'):format(back_name) },
      imports = imports('OneToMany', 'java.util.List', 'java.util.ArrayList'),
    }, {
      name = back_name,
      type = owner,
      annotations = { '@ManyToOne(fetch = FetchType.LAZY)', join_column(back_name) },
      imports = imports('ManyToOne', 'FetchType', 'JoinColumn'),
    }
  end

  if kind == 'OneToOne' then
    return {
      name = name,
      type = target,
      annotations = { '@OneToOne(fetch = FetchType.LAZY)', join_column(name) },
      imports = imports('OneToOne', 'FetchType', 'JoinColumn'),
    }, {
      name = back_name,
      type = owner,
      annotations = { ('@OneToOne(mappedBy = "%s")'):format(name) },
      imports = imports('OneToOne'),
    }
  end

  local join_table = ('@JoinTable(name = "%s_%s", joinColumns = %s, inverseJoinColumns = %s)'):format(
    util.snake(owner),
    util.snake(target),
    join_column(owner),
    join_column(target)
  )

  return {
    name = name,
    type = ('Set<%s>'):format(target),
    init = 'new HashSet<>()',
    annotations = { '@ManyToMany', join_table },
    imports = imports('ManyToMany', 'JoinTable', 'JoinColumn', 'java.util.Set', 'java.util.HashSet'),
  }, {
    name = back_name,
    type = ('Set<%s>'):format(owner),
    init = 'new HashSet<>()',
    annotations = { ('@ManyToMany(mappedBy = "%s")'):format(name) },
    imports = imports('ManyToMany', 'java.util.Set', 'java.util.HashSet'),
  }
end

---A one-to-many without the other side: mappedBy would point nowhere, so it gets a join column.
---@param side java-tools.designer.Side
---@param back_name string
---@param jpa string
function M.unidirectional(side, back_name, jpa)
  side.annotations = { '@OneToMany', join_column(back_name) }
  side.imports[#side.imports + 1] = jpa .. '.JoinColumn'
end

return M
