---@mod java-tools.tools.jpa.console the JPQL console
---
---@brief [[
---Runs the JPQL or HQL under the cursor, or a derived Spring Data method, against the
---datasource of the project and shows the rows in the grid of the database tool, with the
---SQL Hibernate generated beside them.
---
---Nothing runs in a project that is not trusted. A datasource found in the project's files
---goes through the checks of the database tool first. Parameters are asked in one form and
---remembered per query. The schema is only validated and the query runs read-only.
---@brief ]]

local async = require('java-tools.core.async')
local classpath = require('java-tools.tools.jpa.console.classpath')
local form = require('java-tools.tools.jpa.console.form')
local hibernate = require('java-tools.tools.jpa.console.hibernate')
local params = require('java-tools.tools.jpa.console.params')
local show = require('java-tools.tools.jpa.console.show')
local state = require('java-tools.tools.database.state')
local target = require('java-tools.tools.jpa.console.target')
local trust = require('java-tools.tools.database.sources.trust')
local util = require('java-tools.core.util')

local M = {}

local chosen = {} ---@type table<string, string> Datasource id picked per project.

---The JDBC datasource to use: the one picked before, the only one, or one you pick.
---@param root string
---@return java-tools.db.Source|nil, string|nil err
local function datasource(root)
  local list = vim.tbl_filter(function(s)
    return s.kind == 'jdbc'
  end, state.sources(root))

  if #list == 0 then
    return nil, 'No datasource found in application.* or compose files. Add one with :Java database add'
  end

  local known = chosen[root] and state.find(root, chosen[root])

  if known then
    return known
  end

  local src = #list == 1 and list[1]
    or async.select(list, {
      prompt = 'Datasource',
      format_item = function(s)
        return state.label(s, root)
      end,
    })

  if src then
    chosen[root] = src.id
  end

  return src
end

---Why a datasource can't be used by the console, or nil.
---@param src java-tools.db.Source
---@return string|nil
local function unusable(src)
  if (src.url or ''):find('^jdbc:h2:mem:') then
    return (
      '%s is an in-memory H2 that lives inside the app, so nothing outside can read it. '
      .. 'Use a file database or the TCP server of :Java database h2.'
    ):format(src.name)
  end

  local err = async.await(trust.gate, src)

  return err
end

---Asks for the parameters of a query, remembering the answer. Nil when cancelled.
---@param root string
---@param t java-tools.jpa.Target
---@return table[]|nil
local function ask(root, t)
  if #t.params == 0 then
    return {}
  end

  local function validate(values)
    local missing = params.missing(t.params, values)

    if #missing > 0 then
      return 'Missing a value for ' .. table.concat(missing, ', ') .. '. Type null for NULL.'
    end
  end

  local values = async.await(function(cb)
    form.open({ title = t.title, params = t.params, values = params.recall(root, t.id) }, validate, cb)
  end)

  if not values then
    return nil
  end

  params.remember(root, t.id, values)

  return params.bindings(t.params, values)
end

---Runs the query the cursor of `buf` points at. Must be called from the buffer.
---@param buf? integer
function M.run(buf)
  buf = buf or vim.api.nvim_get_current_buf()
  local root = require('java-tools.core.project').root_of(buf)

  if not require('java-tools.core.trust').trusted(root) then
    return util.error('This project is not trusted, so nothing runs. Trust it with :Java trust')
  end

  local cursor = vim.api.nvim_win_get_cursor(0)
  local t, err = target.at(buf, cursor[1] - 1, cursor[2], require('java-tools.java.index').model(root))

  if not t then
    return util.warn(err)
  end

  async.run(function()
    local src, why = datasource(root)
    why = why or (src and unusable(src))

    if not src or why then
      return util.error(why or 'No datasource picked')
    end

    local bindings = ask(root, t)
    local cp, cp_err

    if bindings then
      cp, cp_err = async.await(classpath.resolve, root, buf)
    end

    if not cp then
      return cp_err and util.error(cp_err)
    end

    local st = show.waiting(buf, root, src, t.jpql)
    st.rerun = function()
      M.run(buf)
    end

    hibernate.run(
      root,
      src,
      cp,
      { jpql = t.jpql, params = bindings, max = math.min(st.max, t.limit or st.max) },
      function(res)
        show.answer(buf, st, t.jpql, res)
      end
    )
  end)
end

return M
