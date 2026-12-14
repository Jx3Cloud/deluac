---@mod java-tools.tools.database.results.edit saving edited cells
---
---@brief [[
---Turns cells edited in the grid into UPDATE statements keyed by the primary key,
---shows them, and runs them once confirmed.
---@brief ]]

local grid = require('java-tools.tools.database.grid')
local jdbc = require('java-tools.tools.database.jdbc')
local util = require('java-tools.core.util')

local M = {}

---The table a result comes from: the one every column names, or the FROM of a
---single-table SELECT when the driver doesn't say (SQL Server, Oracle).
---@param st java-tools.db.Results
---@return string|nil
function M.source_table(st)
  local name

  for _, c in ipairs(st.columns or {}) do
    local t = type(c.table) == 'string' and c.table ~= '' and c.table or nil

    if t and name and t:lower() ~= name:lower() then
      return nil
    end

    name = name or t
  end

  if not name then
    local upper = st.sql:upper()

    if upper:find('%sJOIN%s') then
      return nil
    end

    local from = st.sql:match('^%s*[Ss][Ee][Ll][Ee][Cc][Tt].-%s[Ff][Rr][Oo][Mm]%s+([%w_."`%[%]]+)%s*,?')

    -- `FROM a, b` reads from two tables.
    if from and st.sql:match('[Ff][Rr][Oo][Mm]%s+[%w_."`%[%]]+%s*[%w_]*%s*,') then
      return nil
    end

    name = from
  end

  return name and name:gsub('["`%[%]]', '') or nil
end

---Applies edited cells as UPDATE statements after showing them.
---@param st java-tools.db.Results
function M.save(st)
  if not next(st.changed) then
    return
  end

  local tbl = M.source_table(st)

  if not tbl then
    util.warn('Edits only work on results of a single table')
    return
  end

  local info = jdbc.connected(st.root, st.src.id)
  local scope = require('java-tools.tools.database.catalog').scope(info or {})
  local bare = tbl:match('([^.]+)$')

  jdbc.meta(st.root, st.src, 'keys', vim.tbl_extend('force', scope, { table = bare }), function(res)
    local pk = {}

    for _, k in ipairs(res.ok and res.primary or {}) do
      table.insert(pk, tostring(k.column_name))
    end

    -- Some databases store unquoted names in upper or lower case.
    if #pk == 0 then
      jdbc.meta(st.root, st.src, 'keys', vim.tbl_extend('force', scope, { table = bare:upper() }), function(r2)
        for _, k in ipairs(r2.ok and r2.primary or {}) do
          table.insert(pk, tostring(k.column_name))
        end

        M.confirm_updates(st, tbl, pk)
      end)
    else
      M.confirm_updates(st, tbl, pk)
    end
  end)
end

---@param st java-tools.db.Results
---@param tbl string
---@param pk string[]
function M.confirm_updates(st, tbl, pk)
  local all = {}

  for _, p in ipairs(st.pages) do
    vim.list_extend(all, p)
  end

  local product = (jdbc.connected(st.root, st.src.id) or {}).product
  local stmts, err = grid.updates(tbl, st.columns, all, st.changed, pk, grid.dialect(product))

  if not stmts then
    util.error(err --[[@as string]])
    return
  end

  local preview = vim.tbl_map(function(s)
    return s .. ';'
  end, stmts)

  -- The statements show in a float while the choice is open.
  local _, preview_win = vim.lsp.util.open_floating_preview(preview, 'sql', {
    border = 'rounded',
    title = ' These statements will run ',
    max_width = math.floor(vim.o.columns * 0.9),
    focus_id = 'java-tools-db-updates',
  })

  vim.ui.select({ 'Run ' .. #stmts .. ' UPDATE statement(s)', 'Cancel' }, {
    prompt = 'Save edits to ' .. tbl,
  }, function(choice)
    pcall(vim.api.nvim_win_close, preview_win, true)

    if not choice or choice == 'Cancel' then
      return
    end

    local i = 0
    local failed

    local function step()
      i = i + 1

      if i > #stmts then
        if not failed then
          st.changed = {}
          util.notify(('Updated %d row(s)'):format(#stmts))

          if st.rerun then
            st.rerun()
          end
        end

        return
      end

      jdbc.query(st.root, st.src, stmts[i], 1, function(res)
        if not res.ok then
          failed = true
          util.error(('UPDATE failed: %s\n%s'):format(res.error, stmts[i]))
          return
        end

        step()
      end)
    end

    step()
  end)
end

return M
