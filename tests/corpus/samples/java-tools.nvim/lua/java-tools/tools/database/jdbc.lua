---@mod java-tools.tools.database.jdbc the JDBC helper process
---
---@brief [[
---Runs `JavaToolsDb.java`, a small JDK-only program next to this file, as a
---long-lived process per project. It is compiled once into stdpath('cache'), so it
---starts in well under a second, and keeps one connection per datasource open, so
---queries come back without a reconnect.
---
---Requests and answers are lines of JSON over stdin and stdout, matched by id.
---Everything here is asynchronous: callbacks run on the main loop.
---
---The classpath holds the driver jars of the databases in use. Connecting to a
---database whose driver is missing restarts the helper with it added.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

local helper = require('java-tools.tools.database.helper')

---@class java-tools.db.Proc
---@field sys vim.SystemObj
---@field jars string[]
---@field pending table<integer, fun(msg: table)>
---@field queue string[] Lines sent before the helper said it was ready.
---@field ready boolean
---@field drivers string[]
---@field next_id integer
---@field partial string
---@field connected table<string, table> Connection info by source id.
---@field connects table<string, table> The connect request of each source, replayed after a restart.
---@field log string[]

---@type table<string, java-tools.db.Proc>
local procs = {}

---@param proc java-tools.db.Proc
---@param line string
local function on_line(proc, line)
  -- Nulls stay vim.NIL, so a NULL cell keeps its place in a row.
  local ok, msg = pcall(vim.json.decode, line)

  if not ok then
    msg = nil
  end

  if type(msg) ~= 'table' then
    table.insert(proc.log, line)
    return
  end

  if msg.id == 0 and msg.ready then
    proc.ready = true
    proc.drivers = msg.drivers or {}

    for _, l in ipairs(proc.queue) do
      proc.sys:write(l)
    end

    proc.queue = {}
    return
  end

  local cb = proc.pending[msg.id]
  proc.pending[msg.id] = nil

  if cb then
    cb(msg)
  end
end

---Starts the helper of `key` for the project `root` with these jars, stopping an older one.
---@param key string
---@param root string
---@param jars string[]
---@param spec java-tools.db.HelperSpec
---@param cb fun(proc: java-tools.db.Proc|nil, err: string|nil)
local function start(key, root, jars, spec, cb)
  helper.command(spec, jars, function(cmd, err, classes)
    if not cmd then
      return cb(nil, err)
    end

    local old = procs[key]

    if old then
      M.stop(key)
    end

    local cp = vim.list_extend(classes and { classes } or {}, jars)
    local argv = vim.deepcopy(cmd)
    local env

    if classes then
      table.insert(argv, table.concat(cp, util.sep))
      table.insert(argv, spec.main)
    else
      -- Source-launcher mode: the classpath goes through the environment.
      table.remove(argv)
      env = { CLASSPATH = table.concat(cp, util.sep) }
    end

    ---@type java-tools.db.Proc
    local proc = {
      jars = jars,
      pending = {},
      queue = {},
      ready = false,
      drivers = {},
      next_id = 0,
      partial = '',
      connected = {},
      connects = {},
      log = {},
    }

    local ok, sys = pcall(vim.system, argv, {
      stdin = true,
      env = env,
      cwd = root,
      stdout = function(_, data)
        if not data then
          return
        end

        vim.schedule(function()
          local text = proc.partial .. data
          local last = 1

          for line, stop in text:gmatch('([^\n]*)\n()') do
            on_line(proc, line)
            last = stop
          end

          proc.partial = text:sub(last)
        end)
      end,
      stderr = function(_, data)
        if data then
          vim.schedule(function()
            table.insert(proc.log, data)

            if #proc.log > 200 then
              table.remove(proc.log, 1)
            end
          end)
        end
      end,
    }, function(res)
      vim.schedule(function()
        if procs[key] == proc then
          procs[key] = nil
        end

        for id, pcb in pairs(proc.pending) do
          proc.pending[id] = nil
          pcb { id = id, ok = false, error = 'the database helper stopped (exit ' .. res.code .. ')' }
        end
      end)
    end)

    if not ok then
      return cb(nil, tostring(sys))
    end

    proc.sys = sys
    procs[key] = proc

    -- Connections of the process this one replaces come back on their own.
    if old then
      for id, msg in pairs(old.connects) do
        proc.connects[id] = msg
        M.send(key, vim.deepcopy(msg), function(res)
          if res.ok then
            proc.connected[id] = res
          end
        end)
      end
    end

    cb(proc)
  end)
end

---Sends a request to the helper of `root` and calls back with the answer.
---@param root string
---@param msg table without id
---@param cb fun(res: table)
---@return integer|nil id
function M.send(root, msg, cb)
  local proc = procs[root]

  if not proc then
    cb { ok = false, error = 'not connected' }
    return nil
  end

  proc.next_id = proc.next_id + 1
  msg.id = proc.next_id
  proc.pending[msg.id] = cb
  local line = vim.json.encode(msg) .. '\n'

  if proc.ready then
    proc.sys:write(line)
  else
    table.insert(proc.queue, line)
  end

  return msg.id
end

---The key a helper process is known by: the project root, plus the suffix of its spec.
---@param root string
---@param spec? java-tools.db.HelperSpec
---@return string
function M.key(root, spec)
  return root .. (spec or helper.DEFAULT).suffix
end

---Makes sure the helper of `root` has these jars on its classpath.
---@param root string
---@param jars string[]
---@param cb fun(proc: java-tools.db.Proc|nil, err: string|nil)
---@param spec? java-tools.db.HelperSpec Another helper than the JDBC one.
function M.ensure(root, jars, cb, spec)
  spec = spec or helper.DEFAULT
  local key = M.key(root, spec)
  local proc = procs[key]

  if proc then
    local missing = vim.tbl_filter(function(j)
      return not vim.list_contains(proc.jars, j)
    end, jars)

    if #missing == 0 then
      return cb(proc)
    end

    -- Keep the drivers of the old process so its other connections can come back.
    jars = vim.list_extend(vim.deepcopy(proc.jars), missing)
  end

  start(key, root, jars, spec, cb)
end

---Connects a datasource, finding its driver and asking for a password when needed.
---See |java-tools.tools.database.connect|.
---@param root string
---@param src java-tools.db.Source
---@param cb fun(info: table|nil, err: string|nil)
function M.connect(root, src, cb)
  require('java-tools.tools.database.connect').connect(root, src, cb)
end

---Whether a source is connected right now.
---@param root string
---@param id string
---@return table|nil info
function M.connected(root, id)
  local proc = procs[root]
  return proc and proc.connected[id]
end

---Runs SQL on a connected source.
---@param root string
---@param src java-tools.db.Source
---@param sql string
---@param max integer
---@param cb fun(res: table)
---@return integer|nil request id, for cancel
function M.query(root, src, sql, max, cb)
  return M.send(root, { op = 'query', conn = src.id, sql = sql, max = max }, cb)
end

---@param root string
---@param cursor string
---@param max integer
---@param cb fun(res: table)
function M.fetch(root, cursor, max, cb)
  M.send(root, { op = 'fetch', cursor = cursor, max = max }, cb)
end

---@param root string
---@param id integer
function M.cancel(root, id)
  M.send(root, { op = 'cancel', target = id }, function() end)
end

---@param root string
---@param src java-tools.db.Source
---@param what 'schemas'|'tables'|'columns'|'indexes'|'keys'
---@param args table catalog, schema, table
---@param cb fun(res: table)
function M.meta(root, src, what, args, cb)
  M.send(root, vim.tbl_extend('force', { op = 'meta', conn = src.id, what = what }, args), cb)
end

---@param root string
---@param src java-tools.db.Source
function M.disconnect(root, src)
  local proc = procs[root]

  if proc and proc.connected[src.id] then
    proc.connected[src.id] = nil
    proc.connects[src.id] = nil
    M.send(root, { op = 'disconnect', conn = src.id }, function() end)
  end
end

---Stops the helper of a project, closing its connections.
---@param root string
function M.stop(root)
  local proc = procs[root]
  procs[root] = nil

  if proc and proc.sys then
    pcall(function()
      proc.sys:write(nil)
    end)

    vim.defer_fn(function()
      pcall(function()
        proc.sys:kill(15)
      end)
    end, 2000)
  end
end

---Stderr of the helper, for troubleshooting.
---@param root string
---@return string[]
function M.log(root)
  return procs[root] and procs[root].log or {}
end

-- Leaving Neovim closes stdin, and the helper closes its connections.
vim.api.nvim_create_autocmd('VimLeavePre', {
  group = vim.api.nvim_create_augroup('java-tools.database.jdbc', { clear = true }),
  callback = function()
    for root in pairs(procs) do
      M.stop(root)
    end
  end,
})

return M
