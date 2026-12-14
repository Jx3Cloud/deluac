---@mod java-tools.tools.flyway.diff.expected Tables the entities need
---
---@brief [[
---Turns entities into the tables, columns and join tables the database should have.
---@brief ]]

local types = require('java-tools.tools.flyway.diff.types')

local M = {}

---@class java-tools.flyway.ExpectedColumn
---@field name string
---@field type string
---@field nullable boolean
---@field pk boolean
---@field identity boolean
---@field unique boolean
---@field references? string table
---@field attr? java-tools.index.Attribute

---@class java-tools.flyway.ExpectedTable
---@field name string
---@field columns java-tools.flyway.ExpectedColumn[]
---@field entity? java-tools.index.Entity
---@field sequence? string

---Tables the entities need, join tables included.
---@param model java-tools.index.Model
---@param dialect string
---@return java-tools.flyway.ExpectedTable[]
function M.expected(model, dialect)
  local jpql = require('java-tools.tools.jpa.jpql')
  local scanner = require('java-tools.java.scanner')
  local out = {}
  local names = vim.tbl_keys(model.entities)
  table.sort(names)

  for _, name in ipairs(names) do
    local ent = model.entities[name]
    local tbl = { name = ent.table, columns = {}, entity = ent }

    local function add_attr(attr, prefix)
      if attr.kind == 'transient' then
        return
      end

      if attr.kind == 'embedded' then
        local emb = model.embeddables[attr.target]

        for _, a in ipairs(emb and emb.attributes or {}) do
          add_attr(a, (prefix or '') .. '')
        end

        return
      end

      if attr.kind == 'relation' then
        if (attr.relation == 'ManyToOne' or attr.relation == 'OneToOne') and not attr.mapped_by then
          local target = jpql.entity(model, attr.target)
          tbl.columns[#tbl.columns + 1] = {
            name = attr.column,
            type = types.id_type(model, target, dialect),
            nullable = attr.nullable ~= false
              and not (scanner.arg_text(scanner.find(attr.field.annotations, attr.relation), 'optional') == 'false'),
            pk = false,
            identity = false,
            unique = attr.relation == 'OneToOne',
            references = target and target.table,
            attr = attr,
          }
        end

        return
      end

      if attr.relation == 'ElementCollection' then
        return
      end

      local is_id = attr.kind == 'id'
      local strategy = attr.generated or ''

      tbl.columns[#tbl.columns + 1] = {
        name = attr.column,
        type = types.sql_type(model, attr, dialect),
        nullable = (not is_id) and attr.nullable ~= false and not attr.type:match('^[a-z]'),
        pk = is_id,
        identity = is_id and strategy:find('IDENTITY') ~= nil,
        unique = attr.unique == true,
        attr = attr,
      }

      if is_id and (strategy:find('SEQUENCE') or strategy:find('AUTO')) and not strategy:find('UUID') then
        tbl.sequence = ent.table .. '_seq'
      end
    end

    for _, a in ipairs(ent.attributes) do
      add_attr(a)
    end

    out[#out + 1] = tbl

    -- Join tables of owning many-to-many sides.
    for _, a in ipairs(ent.attributes) do
      if a.relation == 'ManyToMany' and not a.mapped_by then
        local target = jpql.entity(model, a.target)
        local jt = scanner.find(a.field.annotations, 'JoinTable')
        local join_name = a.join_table or (ent.table .. '_' .. require('java-tools.java.index').physical(a.name))
        local own_col, inv_col

        if jt then
          local jc = jt.args.joinColumns
          local ic = jt.args.inverseJoinColumns
          local function first_name(v)
            if not v then
              return nil
            end

            local item = v.kind == 'array' and v.value[1] or v

            if item and item.kind == 'annotation' then
              return scanner.arg_string(item.value, 'name')
            end
          end

          own_col, inv_col = first_name(jc), first_name(ic)
        end

        own_col = own_col or (require('java-tools.java.index').physical(ent.name) .. '_id')
        inv_col = inv_col or (require('java-tools.java.index').physical(a.name) .. '_id')

        out[#out + 1] = {
          name = join_name,
          columns = {
            {
              name = own_col,
              type = types.id_type(model, ent, dialect),
              nullable = false,
              pk = true,
              identity = false,
              unique = false,
              references = ent.table,
            },
            {
              name = inv_col,
              type = types.id_type(model, target, dialect),
              nullable = false,
              pk = true,
              identity = false,
              unique = false,
              references = target and target.table,
            },
          },
        }
      end
    end
  end

  return out
end

return M
