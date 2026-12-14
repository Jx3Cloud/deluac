---@mod java-tools.tools.database.browser.load loading browser nodes
---
---@brief [[
---Fetches what a node of the schema browser holds: schemas of a source, tables of a
---schema, and columns, keys and indexes of a table, from the driver's metadata.
---@brief ]]

local catalog = require('java-tools.tools.database.catalog')
local jdbc = require('java-tools.tools.database.jdbc')

local M = {}

---@param v any
---@return string|nil
function M.str(v)
  if v == nil or v == vim.NIL then
    return nil
  end

  return tostring(v)
end

local str = M.str

---@param node java-tools.db.Node
---@param list java-tools.db.Node[]
function M.adopt(node, list)
  for _, c in ipairs(list) do
    c.parent = node
    c.src = c.src or node.src
  end

  node.children = list
end

---Loads the children of a node and calls back.
---@param b java-tools.db.Browser
---@param node java-tools.db.Node
---@param cb fun()
function M.load(b, node, cb)
  local src = node.src --[[@as java-tools.db.Source]]

  local function fail(msg)
    M.adopt(node, { { kind = 'message', label = msg, hl = 'DiagnosticError' } })
    cb()
  end

  if node.kind == 'source' then
    if src.kind == 'redis' then
      node.open = false
      require('java-tools.tools.database.redis_ui').open(b.root, src)
      return cb()
    end

    require('java-tools.tools.database.console').connect(b.root, src, function(ok)
      if not ok then
        return fail('could not connect')
      end

      local info = jdbc.connected(b.root, src.id) or {}
      local scope = catalog.scope(info)

      jdbc.meta(b.root, src, 'schemas', {}, function(res)
        if not res.ok then
          return fail(res.error)
        end

        local list = {}
        local product = (info.product or ''):lower()
        local by_catalog = product:find('mysql') or product:find('mariadb')

        if by_catalog or #(res.schemas or {}) == 0 then
          for _, c in ipairs(res.catalogs or {}) do
            local name = str(c.table_cat)

            if name then
              table.insert(list, {
                kind = 'schema',
                label = name,
                catalog = name,
                open = name == scope.catalog,
                detail = name == scope.catalog and 'default' or nil,
              })
            end
          end
        else
          for _, s in ipairs(res.schemas) do
            local name = str(s.table_schem)

            if name then
              table.insert(list, {
                kind = 'schema',
                label = name,
                schema = name,
                catalog = str(s.table_catalog),
                open = name == scope.schema,
                detail = name == scope.schema and 'default' or nil,
              })
            end
          end
        end

        M.adopt(node, list)

        -- The default schema opens right away.
        local pending = 0

        for _, child in ipairs(list) do
          if child.open then
            pending = pending + 1
            child.loading = true
            M.load(b, child, function()
              child.loading = false
              pending = pending - 1

              if pending == 0 then
                cb()
              end
            end)
          end
        end

        if pending == 0 then
          cb()
        end
      end)
    end)
  elseif node.kind == 'schema' then
    jdbc.meta(b.root, src, 'tables', { catalog = node.catalog, schema = node.schema }, function(res)
      if not res.ok then
        return fail(res.error)
      end

      local list = {}

      for _, t in ipairs(res.tables or {}) do
        local name = str(t.table_name)
        local ttype = str(t.table_type) or 'TABLE'
        table.insert(list, {
          kind = 'table',
          label = name,
          detail = ttype ~= 'TABLE' and ttype ~= 'BASE TABLE' and ttype:lower() or nil,
          catalog = node.catalog,
          schema = node.schema,
          table = name,
        })
      end

      table.sort(list, function(a, c)
        return a.label:lower() < c.label:lower()
      end)

      node.detail = (node.detail and (node.detail .. ', ') or '') .. #list .. ' tables'
      M.adopt(node, list)
      cb()
    end)
  elseif node.kind == 'table' then
    M.adopt(node, {
      {
        kind = 'group',
        label = 'columns',
        group = 'columns',
        catalog = node.catalog,
        schema = node.schema,
        table = node.table,
        open = true,
      },
      {
        kind = 'group',
        label = 'keys',
        group = 'keys',
        catalog = node.catalog,
        schema = node.schema,
        table = node.table,
      },
      {
        kind = 'group',
        label = 'indexes',
        group = 'indexes',
        catalog = node.catalog,
        schema = node.schema,
        table = node.table,
      },
    })
    local cols = node.children[1]
    cols.loading = true
    M.load(b, cols, function()
      cols.loading = false
      cb()
    end)
  elseif node.kind == 'group' then
    local args = { catalog = node.catalog, schema = node.schema, table = node.table }

    jdbc.meta(b.root, src, node.group == 'columns' and 'columns' or node.group, args, function(res)
      if not res.ok then
        return fail(res.error)
      end

      local list = {}

      if node.group == 'columns' then
        for _, c in ipairs(res.columns or {}) do
          local size = str(c.column_size)
          local ctype = (str(c.type_name) or '') .. (size and size ~= '0' and ('(' .. size .. ')') or '')
          local extra = {}

          if str(c.is_nullable) == 'NO' then
            table.insert(extra, 'not null')
          end

          if str(c.column_def) then
            table.insert(extra, 'default ' .. str(c.column_def))
          end

          if str(c.is_autoincrement) == 'YES' then
            table.insert(extra, 'auto')
          end

          table.insert(list, {
            kind = 'leaf',
            label = str(c.column_name),
            detail = ctype .. (#extra > 0 and (' ' .. table.concat(extra, ', ')) or ''),
            table = node.table,
          })
        end
      elseif node.group == 'keys' then
        for _, k in ipairs(res.primary or {}) do
          table.insert(list, {
            kind = 'leaf',
            label = str(k.column_name),
            detail = 'primary key ' .. (str(k.pk_name) or ''),
            hl = 'Special',
          })
        end

        for _, k in ipairs(res.imported or {}) do
          table.insert(list, {
            kind = 'leaf',
            label = str(k.fkcolumn_name),
            detail = ('→ %s.%s  %s'):format(str(k.pktable_name), str(k.pkcolumn_name), str(k.fk_name) or ''),
          })
        end
      else
        local by_name = {}
        local order = {}

        for _, ix in ipairs(res.indexes or {}) do
          local name = str(ix.index_name)

          if name then
            if not by_name[name] then
              by_name[name] = { cols = {}, unique = ix.non_unique == false or str(ix.non_unique) == 'false' }
              table.insert(order, name)
            end

            table.insert(by_name[name].cols, str(ix.column_name))
          end
        end

        for _, name in ipairs(order) do
          local ix = by_name[name]
          table.insert(list, {
            kind = 'leaf',
            label = name,
            detail = (ix.unique and 'unique ' or '') .. '(' .. table.concat(ix.cols, ', ') .. ')',
          })
        end
      end

      if #list == 0 then
        list = { { kind = 'message', label = 'none', hl = 'Comment' } }
      end

      M.adopt(node, list)
      cb()
    end)
  else
    cb()
  end
end

return M
