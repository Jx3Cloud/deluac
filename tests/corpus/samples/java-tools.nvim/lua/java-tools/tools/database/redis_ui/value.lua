---@mod java-tools.tools.database.redis_ui.value Redis value view
---
---@brief [[
---Shows the value of a key in a scratch buffer, laid out for its type.
---@brief ]]

local redis = require('java-tools.tools.database.redis')
local resp = require('java-tools.tools.database.resp')
local util = require('java-tools.core.util')

local M = {}

---Pretty JSON when a string holds JSON.
---@param s string
---@return string[], string filetype
local function maybe_json(s)
  if s:match('^%s*[{%[]') then
    local ok, v = pcall(vim.json.decode, s)

    if ok then
      local pok, pretty = pcall(vim.json.encode, v, { indent = '  ' })

      if pok then
        return vim.split(pretty, '\n', { plain = true }), 'json'
      end
    end
  end

  return vim.split(s, '\n', { plain = true }), 'text'
end

---Shows the value of a key, laid out for its type.
---@param src java-tools.db.Source
---@param key string
---@param kind string
function M.show_value(src, key, kind)
  local function open(lines, ft)
    util.scratch('java-tools://redis/' .. key, lines, { filetype = ft, split = 'botright vnew' })
  end

  local function pairs_view(reply, header)
    local lines = { header }

    for i = 1, #reply, 2 do
      table.insert(lines, ('%s  %s'):format(tostring(reply[i]), tostring(reply[i + 1]):gsub('\n', '↵')))
    end

    open(lines, 'text')
  end

  if kind == 'string' then
    redis.call(src, { 'GET', key }, function(v)
      if type(v) == 'string' then
        local lines, ft = maybe_json(v)
        open(lines, ft)
      else
        open(resp.format(v), 'text')
      end
    end)
  elseif kind == 'hash' then
    redis.call(src, { 'HGETALL', key }, function(v)
      pairs_view(v, '# hash ' .. key .. ' (field  value)')
    end)
  elseif kind == 'list' then
    redis.call(src, { 'LRANGE', key, 0, 999 }, function(v)
      local lines = { '# list ' .. key .. ' (first 1000)' }

      for i, item in ipairs(type(v) == 'table' and v or {}) do
        table.insert(lines, ('%4d  %s'):format(i - 1, tostring(item):gsub('\n', '↵')))
      end

      open(lines, 'text')
    end)
  elseif kind == 'set' then
    redis.call(src, { 'SSCAN', key, 0, 'COUNT', 1000 }, function(v)
      local lines = { '# set ' .. key }

      for _, item in ipairs(type(v) == 'table' and v[2] or {}) do
        table.insert(lines, tostring(item))
      end

      open(lines, 'text')
    end)
  elseif kind == 'zset' then
    redis.call(src, { 'ZRANGE', key, 0, 999, 'WITHSCORES' }, function(v)
      local lines = { '# sorted set ' .. key .. ' (score  member)' }

      for i = 1, #v, 2 do
        table.insert(lines, ('%s  %s'):format(tostring(v[i + 1]), tostring(v[i])))
      end

      open(lines, 'text')
    end)
  elseif kind == 'stream' then
    redis.call(src, { 'XREVRANGE', key, '+', '-', 'COUNT', 200 }, function(v)
      open(vim.list_extend({ '# stream ' .. key .. ' (newest 200)' }, resp.format(v)), 'text')
    end)
  elseif kind == 'ReJSON-RL' then
    redis.call(src, { 'JSON.GET', key }, function(v)
      open(type(v) == 'string' and (maybe_json(v)) or resp.format(v), 'json')
    end)
  else
    redis.call(src, { 'DUMP', key }, function(v)
      open({ '# ' .. kind .. ' ' .. key, ('%d bytes serialized'):format(type(v) == 'string' and #v or 0) }, 'text')
    end)
  end
end

return M
