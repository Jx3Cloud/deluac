---@mod java-tools.tools.database.state datasources of the open project
---
---@brief [[
---Caches the datasources of each project and refreshes them when an
---application*.properties/yml or compose file changes. Pickers and the
---add/remove flows live here.
---@brief ]]

local sources = require('java-tools.tools.database.sources')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

local cache = {} ---@type table<string, { stamp: string, list: java-tools.db.Source[] }>

---@param root string
---@return string
local function stamp(root)
  local parts = {}
  local dirs = require('java-tools.core.project').source_dirs(root, 'resources')

  for _, dir in ipairs(dirs) do
    for name in vim.fs.dir(dir) do
      if name:match('^application') then
        table.insert(parts, name .. '@' .. tostring(util.mtime(vim.fs.joinpath(dir, name))))
      end
    end
  end

  for _, name in ipairs { 'compose.yaml', 'compose.yml', 'docker-compose.yaml', 'docker-compose.yml', '.env' } do
    table.insert(parts, name .. '@' .. tostring(util.mtime(vim.fs.joinpath(root, name))))
  end

  table.insert(parts, tostring(util.mtime(sources.saved_file(root))))
  table.insert(parts, sources.provider_stamp(root))

  return table.concat(parts, '|')
end

---The project root of a buffer: the console's own project, or the file's.
---@param buf? integer
---@return string
function M.root(buf)
  buf = buf or vim.api.nvim_get_current_buf()
  local db = vim.b[buf].java_tools_db

  if db then
    return db.root
  end

  local path = vim.api.nvim_buf_get_name(buf)

  if path == '' or path:match('^%a+://') then
    path = vim.fs.joinpath(vim.fn.getcwd(), 'x')
  end

  return require('java-tools.core.jdtls').root(path)
end

---Datasources of a project, cached until a config file changes.
---@param root string
---@return java-tools.db.Source[]
function M.sources(root)
  local s = stamp(root)
  local c = cache[root]

  if c and c.stamp == s then
    return c.list
  end

  local list = sources.discover(root)

  -- Keep the session's objects so connection state and typed passwords survive.
  if c then
    local old = {}

    for _, src in ipairs(c.list) do
      old[src.id] = src
    end

    for i, src in ipairs(list) do
      if old[src.id] then
        list[i] = vim.tbl_extend('force', old[src.id], src)
      end
    end
  end

  for _, src in ipairs(list) do
    src.password = src.password or sources.session_passwords[src.id]
  end

  cache[root] = { stamp = s, list = list }

  return list
end

---@param root string
---@param id string
---@return java-tools.db.Source|nil
function M.find(root, id)
  for _, s in ipairs(M.sources(root)) do
    if s.id == id then
      return s
    end
  end
end

---@param src java-tools.db.Source
---@return string
function M.label(src, root)
  local connected = src.kind == 'redis' and require('java-tools.tools.database.redis').is_connected(src)
    or require('java-tools.tools.database.jdbc').connected(root, src.id) ~= nil

  return ('%s %s  %s'):format(connected and '●' or '○', src.name, src.origin)
end

---Picks a datasource. With one, it is used right away.
---@param root string
---@param kind? 'jdbc'|'redis'
---@param cb fun(src: java-tools.db.Source)
function M.pick(root, kind, cb)
  local list = vim.tbl_filter(function(s)
    return not kind or s.kind == kind
  end, M.sources(root))

  if #list == 0 then
    vim.ui.select({ 'Add a connection', 'Cancel' }, {
      prompt = 'No ' .. (kind == 'redis' and 'Redis ' or '') .. 'datasource found in application.* or compose files',
    }, function(choice)
      if choice == 'Add a connection' then
        M.add(root, cb)
      end
    end)

    return
  end

  if #list == 1 then
    return cb(list[1])
  end

  vim.ui.select(list, {
    prompt = 'Datasource',
    format_item = function(s)
      return M.label(s, root)
    end,
  }, function(s)
    if s then
      cb(s)
    end
  end)
end

---Adds a saved connection, asking for its details.
---@param root string
---@param cb? fun(src: java-tools.db.Source)
function M.add(root, cb)
  vim.ui.select({ 'JDBC URL', 'Redis' }, { prompt = 'Connection type' }, function(kind)
    if not kind then
      return
    end

    local function finish(src)
      vim.ui.select({ 'No', 'Yes' }, { prompt = 'Save the password to disk? (plain text)' }, function(save_pw)
        src.save_password = save_pw == 'Yes'
        src.saved = true
        src.origin = 'saved'
        src.id = vim.fn.sha256(vim.inspect { src.url, src.host, src.port, src.user, os.time() }):sub(1, 10)

        if src.password and not src.save_password then
          sources.session_passwords[src.id] = src.password
        end
        local all = M.sources(root)
        table.insert(all, src)
        sources.save(root, all)
        cache[root] = nil
        util.notify('Added ' .. src.name)

        if cb then
          cb(M.find(root, src.id) or src)
        end
      end)
    end

    if kind == 'Redis' then
      ui.prompt({ prompt = 'Redis URL: ', default = 'redis://localhost:6379/0' }, function(url)
        local r = url and sources.parse_redis_url(url)

        if not r then
          return
        end

        finish {
          kind = 'redis',
          name = 'Redis ' .. r.host .. ':' .. r.port,
          host = r.host,
          port = r.port,
          user = r.user,
          password = r.password,
          db = r.db or 0,
        }
      end)

      return
    end

    ui.prompt({ prompt = 'JDBC URL: ', default = 'jdbc:postgresql://localhost:5432/' }, function(url)
      if not url or url == '' then
        return
      end

      ui.prompt({ prompt = 'User: ' }, function(user)
        ui.prompt({ prompt = 'Password: ' }, function(password)
          local d = sources.driver_for(url)
          ui.prompt({
            prompt = 'Name: ',
            default = (d and d.name or 'JDBC') .. ' ' .. sources.short_name(url),
          }, function(name)
            finish {
              kind = 'jdbc',
              url = url,
              user = user ~= '' and user or nil,
              password = password ~= '' and password or nil,
              name = name or url,
            }
          end)
        end)
      end)
    end)
  end)
end

---Removes a saved connection.
---@param root string
function M.remove(root)
  local saved = vim.tbl_filter(function(s)
    return s.saved
  end, M.sources(root))

  if #saved == 0 then
    util.notify('No saved connections. The others come from your config files.')
    return
  end

  vim.ui.select(saved, {
    prompt = 'Remove connection',
    format_item = function(s)
      return s.name
    end,
  }, function(s)
    if not s then
      return
    end

    local rest = vim.tbl_filter(function(x)
      return x.id ~= s.id
    end, M.sources(root))
    sources.save(root, rest)
    cache[root] = nil
    util.notify('Removed ' .. s.name)
  end)
end

return M
