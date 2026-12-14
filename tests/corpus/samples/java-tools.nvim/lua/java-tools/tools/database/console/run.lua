---@mod java-tools.tools.database.console.run Console runs
---
---@brief [[
---Connects to a datasource and runs the statements of a console, one after the other,
---showing the last result set. Also cancels a running query.
---@brief ]]

local catalog = require('java-tools.tools.database.catalog')
local jdbc = require('java-tools.tools.database.jdbc')
local results = require('java-tools.tools.database.results')
local sql = require('java-tools.tools.database.sql')
local state = require('java-tools.tools.database.state')
local util = require('java-tools.core.util')
local history = require('java-tools.tools.database.console.history')

local M = {}

---Connects, telling the user what happens, and loads the completion catalog.
---@param root string
---@param src java-tools.db.Source
---@param cb fun(ok: boolean)
function M.connect(root, src, cb)
  if jdbc.connected(root, src.id) then
    return cb(true)
  end

  local progress = require('java-tools.core.progress')
  local token = progress.begin('Connecting to ' .. src.name)

  jdbc.connect(root, src, function(info, err)
    if not info then
      progress.finish(token, 'Could not connect to ' .. src.name, true)
      util.error(('Could not connect to %s: %s'):format(src.name, err))

      if src.note then
        util.notify(src.note)
      end

      return cb(false)
    end

    progress.finish(token, ('Connected to %s (%s %s)'):format(src.name, info.product, info.version))

    if src.note then
      util.notify(src.note)
    end

    catalog.load(root, src)
    cb(true)
  end)
end

---Runs statements of a console, one after the other.
---@param buf integer
---@param text string
function M.run_text(buf, text)
  local db = vim.b[buf].java_tools_db

  if not db then
    util.warn('Not a database console. Open one with :Java database console')
    return
  end

  local src = state.find(db.root, db.id)

  if not src then
    util.error('The datasource of this console is gone')
    return
  end

  local stmts = sql.split(text)

  if #stmts == 0 then
    return
  end

  local st = results.for_console(buf, db.root, src)

  M.connect(db.root, src, function(ok)
    if not ok then
      return
    end

    local i = 0
    local total_ms = 0
    local ddl = false
    -- Rows changed by the statements before the last, so a batch reports its total.
    local earlier = 0

    local function step()
      i = i + 1
      local s = stmts[i]
      history.history_add(db.root, src, s.text)

      if
        s.text:match('^%s*[Cc][Rr][Ee][Aa][Tt][Ee]')
        or s.text:match('^%s*[Aa][Ll][Tt][Ee][Rr]')
        or s.text:match('^%s*[Dd][Rr][Oo][Pp]')
      then
        ddl = true
      end

      local id = jdbc.query(db.root, src, s.text, st.max, function(res)
        total_ms = total_ms + (res.ms or 0)

        if not res.ok or i == #stmts then
          if res.ok and #stmts > 1 then
            res.ms = total_ms

            if earlier > 0 then
              table.insert(res.results, 1, { count = earlier })
            end
          end

          if not res.ok and #stmts > 1 then
            res.error = ('Statement %d of %d failed:\n%s\n\n%s'):format(i, #stmts, res.error, s.text)
          end

          results.show(st, s.text, res)

          if ddl and res.ok then
            catalog.refresh(db.root, src)
          end

          return
        end

        for _, r in ipairs(res.results or {}) do
          if type(r.count) == 'number' and r.count > 0 then
            earlier = earlier + r.count
          end
        end

        step()
      end)

      results.running(st, s.text, id)
    end

    st.rerun = function()
      M.run_text(buf, text)
    end

    step()
  end)
end

---Runs the statement under the cursor.
---@param buf? integer
function M.run_current(buf)
  buf = buf or vim.api.nvim_get_current_buf()
  local lines = vim.api.nvim_buf_get_lines(buf, 0, -1, false)
  local row = vim.api.nvim_win_get_cursor(0)[1] - 1
  local s = sql.at(lines, row)

  if s then
    -- Flash what runs.
    local ns = vim.api.nvim_create_namespace('java-tools.database.flash')
    vim.api.nvim_buf_set_extmark(buf, ns, s.srow, 0, {
      end_row = s.erow,
      end_col = #(lines[s.erow + 1] or ''),
      hl_group = 'Visual',
    })
    vim.defer_fn(function()
      pcall(vim.api.nvim_buf_clear_namespace, buf, ns, 0, -1)
    end, 200)

    M.run_text(buf, s.text)
  end
end

---Runs the lines of a range.
---@param buf integer
---@param line1 integer
---@param line2 integer
function M.run_range(buf, line1, line2)
  local lines = vim.api.nvim_buf_get_lines(buf, line1 - 1, line2, false)
  M.run_text(buf, table.concat(lines, '\n'))
end

---Cancels the running query of a console.
---@param buf integer
function M.cancel(buf)
  local key = vim.b[buf].java_tools_db_results
  local st = key and results.get(key) or results.get(buf)

  if st and st.running then
    st.cancelled = true
    jdbc.cancel(st.root, st.running)
    util.notify('Cancelling…')
  end
end

return M
