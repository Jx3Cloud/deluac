---@mod java-tools.tools.database.redis Redis client
---
---@brief [[
---A small Redis client over a libuv TCP socket: no redis-cli or Java needed.
---Replies come back in order, so callbacks wait in a queue. Callbacks run on the
---main loop. AUTH and SELECT are sent on connect.
---@brief ]]

local resp = require('java-tools.tools.database.resp')

local M = {}

---@class java-tools.db.Redis
---@field tcp uv.uv_tcp_t
---@field queue fun(reply: any)[]
---@field closed boolean
---@field src java-tools.db.Source

local clients = {} ---@type table<string, java-tools.db.Redis>

---@param client java-tools.db.Redis
---@param args (string|number)[]
---@param cb? fun(reply: any)
local function send(client, args, cb)
  if client.closed then
    if cb then
      vim.schedule(function()
        cb { err = 'connection closed' }
      end)
    end

    return
  end

  table.insert(client.queue, cb or function() end)
  client.tcp:write(resp.encode(args))
end

---Connects to a Redis source, reusing an open connection.
---@param src java-tools.db.Source
---@param cb fun(client: java-tools.db.Redis|nil, err: string|nil)
function M.connect(src, cb)
  local existing = clients[src.id]

  if existing and not existing.closed then
    return cb(existing)
  end

  require('java-tools.tools.database.sources.trust').gate(src, function(err)
    if err then
      return cb(nil, err)
    end

    M.open(src, cb)
  end)
end

---Opens the connection to a Redis source that passed the trust check.
---@param src java-tools.db.Source
---@param cb fun(client: java-tools.db.Redis|nil, err: string|nil)
function M.open(src, cb)
  vim.uv.getaddrinfo(src.host or 'localhost', nil, { socktype = 'stream' }, function(err, res)
    if err or not res or not res[1] then
      return vim.schedule(function()
        cb(nil, 'Cannot resolve ' .. tostring(src.host) .. ': ' .. tostring(err))
      end)
    end

    local tcp = assert(vim.uv.new_tcp())
    ---@type java-tools.db.Redis
    local client = { tcp = tcp, queue = {}, closed = false, src = src }
    local decoder = resp.decoder()

    tcp:connect(res[1].addr, src.port or 6379, function(cerr)
      if cerr then
        tcp:close()
        return vim.schedule(function()
          cb(nil, ('Cannot connect to %s:%s: %s'):format(src.host, src.port, cerr))
        end)
      end

      tcp:read_start(function(rerr, data)
        if rerr or not data then
          client.closed = true
          pcall(tcp.close, tcp)

          vim.schedule(function()
            for _, q in ipairs(client.queue) do
              q { err = 'connection closed' }
            end

            client.queue = {}
          end)

          return
        end

        local replies = decoder.feed(data)

        vim.schedule(function()
          for _, r in ipairs(replies) do
            local q = table.remove(client.queue, 1)

            if q then
              q(r)
            end
          end
        end)
      end)

      vim.schedule(function()
        clients[src.id] = client

        local function selected()
          if (src.db or 0) ~= 0 then
            send(client, { 'SELECT', src.db }, function(r)
              if type(r) == 'table' and r.err then
                return cb(nil, r.err)
              end

              cb(client)
            end)
          else
            cb(client)
          end
        end

        if src.password and src.password ~= '' then
          local args = src.user and { 'AUTH', src.user, src.password } or { 'AUTH', src.password }

          send(client, args, function(r)
            if type(r) == 'table' and r.err then
              M.close(src)
              return cb(nil, 'AUTH failed: ' .. r.err)
            end

            selected()
          end)
        else
          selected()
        end
      end)
    end)
  end)
end

---Runs one command.
---@param src java-tools.db.Source
---@param args (string|number)[]
---@param cb fun(reply: any)
function M.call(src, args, cb)
  M.connect(src, function(client, err)
    if not client then
      return cb { err = err }
    end

    send(client, args, cb)
  end)
end

---Calls `cb` with every key matching `pattern`, scanning in batches so a big
---keyspace never blocks Redis or Neovim. Stops at `limit` keys.
---@param src java-tools.db.Source
---@param pattern string
---@param limit integer
---@param cb fun(keys: string[]|nil, err: string|nil, truncated: boolean)
function M.scan(src, pattern, limit, cb)
  local keys = {}

  local function step(cursor)
    M.call(src, { 'SCAN', cursor, 'MATCH', pattern, 'COUNT', 1000 }, function(r)
      if type(r) ~= 'table' or r.err then
        return cb(nil, r and r.err or 'bad SCAN reply', false)
      end

      for _, k in ipairs(r[2] or {}) do
        table.insert(keys, k)
      end

      if #keys >= limit then
        return cb(vim.list_slice(keys, 1, limit), nil, true)
      end

      if r[1] == '0' then
        table.sort(keys)
        return cb(keys, nil, false)
      end

      step(r[1])
    end)
  end

  step('0')
end

---@param src java-tools.db.Source
function M.close(src)
  local c = clients[src.id]
  clients[src.id] = nil

  if c and not c.closed then
    c.closed = true
    pcall(c.tcp.close, c.tcp)
  end
end

---@param src java-tools.db.Source
---@return boolean
function M.is_connected(src)
  local c = clients[src.id]
  return c ~= nil and not c.closed
end

return M
