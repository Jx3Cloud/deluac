---@mod java-tools.tools.database databases
---
---@brief [[
---A database client in Neovim, aware of Spring Boot.
---
---It finds the project's databases where Spring Boot would: spring.datasource.*,
---spring.r2dbc.* and spring.data.redis.* in application.properties/yml (each
---profile too, `${VAR:default}` resolved), and the database services of
---compose.yaml. You can add your own connections as well.
---
---SQL runs through a small JDBC helper using the drivers already in your project
---(or the Maven/Gradle caches), so H2, PostgreSQL, MySQL, MariaDB, SQL Server,
---Oracle, SQLite and others work with nothing to install. Redis is spoken to
---directly.
---
---Actions (`:Java database {action}`), keys under the prefix:
---  qs  schema   the schema browser
---  qq  console  the SQL console of a datasource (Redis: the command console)
---  qc  connect  pick a datasource and open its console
---  qr  run      run the statement under the cursor, or the selection
---  qx  cancel   cancel the running query
---  qh  history  earlier statements of this datasource
---  qk  redis    the Redis key browser
---  qa  add      add a connection
---  qd  disconnect
---  q2  h2       in-memory H2 of the running app: its console, or over TCP
---       remove   remove a saved connection
---
---In-memory H2 (`jdbc:h2:mem:`) exists only inside the running app. `h2` opens
---the app's H2 console when it is on, or adds a dev-profile configuration that
---serves the database over TCP and then connects to it.
---
---Options (`tools.database`):
---  `max_rows`          rows per page, 500 by default
---  `max_column_width`  cut wider values in the grid, 40 by default
---  `redis_max_keys`    keys the browser lists, 5000 by default
---  `history`           history lines kept per project, 1000 by default
---@brief ]]

local M = {
  desc = 'Database browser, SQL console and Redis, from your Spring config',
}

local function state()
  return require('java-tools.tools.database.state')
end

---@return string root
local function root()
  return state().root()
end

---Whether the current buffer is a SQL console.
---@return boolean
local function in_console()
  return vim.b.java_tools_db ~= nil
end

M.actions = {
  schema = {
    desc = 'Open the database schema browser',
    impl = function()
      require('java-tools.tools.database.browser').open(root())
    end,
  },
  console = {
    desc = 'Open the SQL or Redis console of a datasource',
    impl = function()
      local r = root()

      state().pick(r, nil, function(src)
        if src.kind == 'redis' then
          require('java-tools.tools.database.redis_ui').console(r, src)
        else
          require('java-tools.tools.database.console').open(r, src)
        end
      end)
    end,
  },
  connect = {
    desc = 'Connect to a datasource',
    impl = function()
      local r = root()

      state().pick(r, nil, function(src)
        if src.kind == 'redis' then
          require('java-tools.tools.database.redis_ui').open(r, src)
        else
          require('java-tools.tools.database.console').open(r, src)
        end
      end)
    end,
  },
  run = {
    desc = 'Run the SQL statement under the cursor or the selection',
    ft = { 'sql' },
    impl = function(_, opts)
      if not in_console() then
        require('java-tools.core.util').warn('Not a database console. Open one with :Java database console')
        return
      end

      local console = require('java-tools.tools.database.console')

      if opts and opts.range == 2 then
        console.run_range(vim.api.nvim_get_current_buf(), opts.line1, opts.line2)
      else
        console.run_current()
      end
    end,
  },
  cancel = {
    desc = 'Cancel the running query',
    ft = { 'sql' },
    impl = function()
      require('java-tools.tools.database.console').cancel(vim.api.nvim_get_current_buf())
    end,
  },
  history = {
    desc = 'Insert an earlier statement of this datasource',
    ft = { 'sql' },
    impl = function()
      require('java-tools.tools.database.console').history(vim.api.nvim_get_current_buf())
    end,
  },
  redis = {
    desc = 'Open the Redis key browser',
    impl = function()
      local r = root()

      state().pick(r, 'redis', function(src)
        require('java-tools.tools.database.redis_ui').open(r, src)
      end)
    end,
  },
  h2 = {
    desc = 'Reach the in-memory H2 of the running app',
    impl = function()
      require('java-tools.tools.database.h2').open(root())
    end,
  },
  add = {
    desc = 'Add a database connection',
    impl = function()
      state().add(root())
    end,
  },
  remove = {
    desc = 'Remove a saved database connection',
    impl = function()
      state().remove(root())
    end,
  },
  disconnect = {
    desc = 'Disconnect a datasource',
    impl = function()
      local r = root()
      local jdbc = require('java-tools.tools.database.jdbc')
      local redis = require('java-tools.tools.database.redis')
      local connected = vim.tbl_filter(function(s)
        return s.kind == 'redis' and redis.is_connected(s) or jdbc.connected(r, s.id) ~= nil
      end, state().sources(r))

      if #connected == 0 then
        require('java-tools.core.util').notify('Nothing is connected')
        return
      end

      vim.ui.select(connected, {
        prompt = 'Disconnect',
        format_item = function(s)
          return s.name
        end,
      }, function(s)
        if s then
          if s.kind == 'redis' then
            redis.close(s)
          else
            jdbc.disconnect(r, s)
          end
        end
      end)
    end,
  },
}

local SQL = { 'java', 'sql', 'xml', 'yaml', 'jproperties', 'html', 'java-tools-db-results' }

M.keys = {
  { 'qs', 'schema', ft = SQL },
  { 'qq', 'console', ft = SQL },
  { 'qc', 'connect', ft = SQL },
  { 'qr', 'run', mode = { 'n', 'x' }, ft = { 'sql' } },
  { 'qx', 'cancel', ft = { 'sql' } },
  { 'qh', 'history', ft = { 'sql' } },
  { 'qk', 'redis', ft = SQL },
  { 'qa', 'add', ft = SQL },
  { 'qd', 'disconnect', ft = SQL },
  { 'q2', 'h2', ft = SQL },
}

M.setup = function()
  -- Consoles opened from disk find their datasource again.
  vim.api.nvim_create_autocmd('BufReadPost', {
    group = vim.api.nvim_create_augroup('java-tools.database', { clear = true }),
    pattern = '*/java-tools/db/consoles/*.sql',
    callback = function(args)
      require('java-tools.tools.database.console').attach(args.buf)
    end,
  })
end

local KIND = vim.lsp.protocol.CompletionItemKind

M.server = {
  filetypes = { 'sql' },
  trigger_characters = { '.', ' ' },

  ---Tables and columns of the console's database, from the cached catalog.
  completion = function(ctx)
    local db = vim.b[ctx.buf].java_tools_db

    if not db then
      return nil
    end

    local cat = require('java-tools.tools.database.catalog').get(db.id)

    if not cat then
      return nil
    end

    local sql = require('java-tools.tools.database.sql')
    local stmt = sql.at(ctx.lines, ctx.row)
    local from = stmt and math.min(stmt.srow, ctx.row) or ctx.row
    local parts = {}

    for r = from, ctx.row - 1 do
      table.insert(parts, ctx.lines[r + 1])
    end

    table.insert(parts, ctx.before)
    local before = table.concat(parts, '\n')
    local whole = stmt and stmt.text or before
    local where = sql.context(before)
    local aliases = require('java-tools.sql.statement').tables(whole)
    local items = {}

    local function columns_of(tname)
      local t = cat.tables[(tname:match('([^.]+)$') or tname):lower()]
      return t and t.columns or {}, t
    end

    local function add_column(c, tname)
      table.insert(items, {
        label = c.name,
        kind = KIND.Field,
        detail = c.type .. (c.nullable and '' or ' not null'),
        documentation = tname and (tname .. '.' .. c.name .. (c.default and (' default ' .. c.default) or '')) or nil,
        sortText = '0' .. c.name,
      })
    end

    if where.kind == 'columns' then
      local tname = aliases[where.qualifier:lower()] or where.qualifier
      local cols, t = columns_of(tname)

      for _, c in ipairs(cols) do
        add_column(c, t and t.name)
      end

      return items
    end

    for _, t in pairs(cat.tables) do
      table.insert(items, {
        label = t.name,
        kind = KIND.Class,
        detail = t.type:lower() .. ' · ' .. #t.columns .. ' columns',
        sortText = (where.kind == 'tables' and '0' or '1') .. t.name,
      })
    end

    if where.kind == 'tables' then
      return items
    end

    local seen = {}

    for _, tname in pairs(aliases) do
      local cols, t = columns_of(tname)

      if t and not seen[t.name] then
        seen[t.name] = true

        for _, c in ipairs(cols) do
          add_column(c, t.name)
        end
      end
    end

    for _, kw in ipairs(require('java-tools.sql.statement').KEYWORDS) do
      table.insert(items, { label = kw, kind = KIND.Keyword, sortText = '2' .. kw })
    end

    return items
  end,

  ---Columns of a table name under the cursor.
  hover = function(ctx)
    local db = vim.b[ctx.buf].java_tools_db

    if not db then
      return nil
    end

    local cat = require('java-tools.tools.database.catalog').get(db.id)
    local word = ctx.line:sub(1, ctx.col + 1):match('([%w_]+)$')
    word = word and (word .. (ctx.line:sub(ctx.col + 2):match('^([%w_]*)') or ''))
    local t = cat and word and cat.tables[word:lower()]

    if not t then
      return nil
    end

    local lines = { '**' .. t.name .. '** ' .. t.type:lower(), '' }

    for _, c in ipairs(t.columns) do
      table.insert(lines, ('- `%s` %s%s'):format(c.name, c.type, c.nullable and '' or ' not null'))
    end

    return table.concat(lines, '\n')
  end,
}

M.health = function()
  local h = vim.health
  local java = require('java-tools.core.runtimes').server_java()

  if not java then
    h.error('No JDK 21+ for the JDBC helper')
    return
  end

  local javac = vim.fs.joinpath(vim.fs.dirname(java), 'javac')

  if vim.fn.executable(javac) == 1 then
    h.ok('javac found, the JDBC helper is compiled once and cached')
  else
    h.info('No javac next to ' .. java .. '. The JDBC helper runs from source, a bit slower to start.')
  end

  local ok, list = pcall(function()
    return state().sources(root())
  end)

  if not ok or #list == 0 then
    h.info('No datasource in this project. Add one with :Java database add')
    return
  end

  local sources = require('java-tools.tools.database.sources')
  local drivers = require('java-tools.tools.database.drivers')

  for _, s in ipairs(list) do
    if s.kind == 'redis' then
      h.ok(('%s from %s'):format(s.name, s.origin))
    else
      local d = sources.driver_for(s.url)
      local jar

      for _, ga in ipairs(d and d.artifacts or {}) do
        jar = jar or drivers.from_m2(ga) or drivers.from_gradle(ga) or drivers.from_cache(ga)
      end

      if jar then
        h.ok(('%s from %s, driver %s'):format(s.name, s.origin, vim.fs.basename(jar)))
      else
        h.warn(('%s from %s: no %s driver found locally'):format(s.name, s.origin, d and d.name or 'JDBC'), {
          'It is downloaded from Maven Central when you connect, after you agree',
        })
      end
    end

    if s.note then
      h.info(s.note)
    end
  end
end

return M
