---@mod java-tools.tools.jpa.actions entities panel and jumps

local async = require('java-tools.core.async')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

local function index()
  return require('java-tools.java.index')
end

---Opens the entities panel.
---@param root string
function M.panel(root)
  index().ready(root, function()
    require('java-tools.java.panel').open {
      name = 'java-tools://entities',
      title = 'Entities',
      position = 'right',
      build = function()
        local m = index().model(root)
        local schema = require('java-tools.tools.flyway.schema').get(root)
        local names = vim.tbl_keys(m.entities)
        table.sort(names)
        local nodes = {}

        for _, name in ipairs(names) do
          local e = m.entities[name]
          local children = {}

          for _, a in ipairs(e.attributes) do
            local icon = a.kind == 'id' and '󰌋 ' or (a.kind == 'relation' and '󰌹 ' or '  ')
            local detail = a.relation
                and (a.relation .. ' → ' .. a.target .. (a.mapped_by and (' (mappedBy ' .. a.mapped_by .. ')') or ''))
              or (a.type .. (a.column and ('  ' .. a.column) or ''))
            local target = a.relation and m.entities[a.target]

            children[#children + 1] = {
              text = icon .. a.name,
              detail = detail,
              hl = a.kind == 'id' and 'Constant' or (a.kind == 'relation' and 'Type' or 'Identifier'),
              data = { entity = e, attr = a, target = target },
              action = function()
                util.jump(a.path, a.field.row, a.field.col)
              end,
            }
          end

          local tbl = schema.tables[e.table:lower()]

          nodes[#nodes + 1] = {
            text = '󰆼 ' .. e.class,
            detail = e.table .. (next(schema.tables) and not tbl and '  (no table in migrations)' or ''),
            hl = 'Type',
            children = children,
            data = { entity = e },
            action = nil,
          }
        end

        return nodes
      end,
      keys = {
        {
          'gd',
          'go to the entity or attribute',
          function(node)
            local d = node and node.data

            if d and d.attr then
              vim.cmd('wincmd p')
              util.jump(d.attr.path, d.attr.field.row, d.attr.field.col)
            elseif d and d.entity then
              vim.cmd('wincmd p')
              util.jump(d.entity.path, d.entity.type.row, d.entity.type.col)
            end
          end,
        },
        {
          'gt',
          'go to the target entity of a relation',
          function(node)
            local d = node and node.data

            if d and d.target then
              vim.cmd('wincmd p')
              util.jump(d.target.path, d.target.type.row, d.target.type.col)
            end
          end,
        },
        {
          'r',
          'create a repository',
          function(node)
            local d = node and node.data

            if d and d.entity then
              vim.cmd('wincmd p')
              require('java-tools.tools.jpa.gen').repository(root, d.entity.class)
            end
          end,
        },
        {
          'd',
          'create a DTO',
          function(node)
            local d = node and node.data

            if d and d.entity then
              vim.cmd('wincmd p')
              require('java-tools.tools.jpa.gen').dto(root, d.entity.class)
            end
          end,
        },
        {
          'D',
          'show DDL',
          function(node)
            local d = node and node.data

            if d and d.entity then
              require('java-tools.tools.jpa.gen').ddl(root, d.entity.class)
            end
          end,
        },
        {
          'm',
          'go to the table in the migrations',
          function(node)
            local d = node and node.data
            local schema = require('java-tools.tools.flyway.schema').get(root)
            local tbl = d and d.entity and schema.tables[d.entity.table:lower()]

            if tbl then
              local col = d.attr and d.attr.column and tbl.by_name[d.attr.column:lower()]
              local o = col and col.origin or tbl.origin
              vim.cmd('wincmd p')
              util.jump(o.file, o.row, o.col)
            else
              util.warn('No table for this entity in the migrations')
            end
          end,
        },
      },
    }
  end)
end

---Picker of what relates to the entity, repository or table under the cursor.
---@param root string
function M.goto_related(root)
  async.run(function()
    local m = index().wait(root) and index().model(root)
    local schema = require('java-tools.tools.flyway.schema').get(root)
    local path = vim.api.nvim_buf_get_name(0)
    local ent

    for _, e in pairs(m.entities) do
      if e.path == path then
        ent = e
      end
    end

    if not ent then
      for _, r in ipairs(m.repositories) do
        if r.path == path and r.entity then
          ent = m.entities[r.entity]
        end
      end
    end

    if not ent and vim.bo.filetype == 'sql' then
      local word = vim.fn.expand('<cword>'):lower()

      for _, e in pairs(m.entities) do
        if e.table:lower() == word then
          ent = e
        end
      end
    end

    if not ent then
      local list = vim.tbl_values(m.entities)
      table.sort(list, function(a, b)
        return a.class < b.class
      end)
      ent = ui.pick_one(list, 'Entity', function(e)
        return e.class
      end)
    end

    if not ent then
      return
    end

    local targets = {
      { label = 'Entity ' .. ent.class, path = ent.path, row = ent.type.row, col = ent.type.col },
    }

    for _, r in ipairs(m.repositories) do
      if r.entity == ent.class then
        targets[#targets + 1] =
          { label = 'Repository ' .. r.type.name, path = r.path, row = r.type.row, col = r.type.col }
      end
    end

    local tbl = schema.tables[ent.table:lower()]

    if tbl then
      for _, o in ipairs(tbl.history) do
        targets[#targets + 1] = {
          label = ('%s %s in %s'):format(o.action, tbl.name, vim.fs.basename(o.file)),
          path = o.file,
          row = o.row,
          col = o.col,
        }
      end
    end

    for name, list in pairs(m.types) do
      if name:match('^' .. ent.class .. '%u%l') and name ~= ent.class then
        for _, t in ipairs(list) do
          targets[#targets + 1] = { label = name, path = t.path, row = t.type.row, col = t.type.col }
        end
      end
    end

    local pick = ui.pick_one(targets, 'Go to', function(t)
      return t.label
    end)

    if pick then
      util.jump(pick.path, pick.row, pick.col)
    end
  end)
end

return M
