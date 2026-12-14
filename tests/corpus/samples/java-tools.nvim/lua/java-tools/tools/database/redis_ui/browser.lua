---@mod java-tools.tools.database.redis_ui.browser Redis key browser
---
---@brief [[
---Lists the keys matching a pattern with their type and TTL, and acts on the key
---under the cursor: show, delete, rename and set the TTL.
---@brief ]]

local redis = require('java-tools.tools.database.redis')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')
local value = require('java-tools.tools.database.redis_ui.value')
local console = require('java-tools.tools.database.redis_ui.console')

local M = {}

local MAX_KEYS = 5000

local function config()
  return require('java-tools.config.internal').tool('database')
end

---@class java-tools.db.RedisBrowser
---@field buf integer
---@field src java-tools.db.Source
---@field pattern string
---@field keys { name: string, type?: string, ttl?: integer }[]
---@field truncated boolean

local ns = vim.api.nvim_create_namespace('java-tools.database.redis')

---@param ttl integer|nil
---@return string
local function ttl_text(ttl)
  if not ttl or ttl == -1 then
    return ''
  end

  if ttl == -2 then
    return 'gone'
  end

  if ttl >= 86400 then
    return ('%dd'):format(math.floor(ttl / 86400))
  elseif ttl >= 3600 then
    return ('%dh'):format(math.floor(ttl / 3600))
  elseif ttl >= 60 then
    return ('%dm'):format(math.floor(ttl / 60))
  end

  return ttl .. 's'
end

---@param b java-tools.db.RedisBrowser
local function render(b)
  if not vim.api.nvim_buf_is_valid(b.buf) then
    return
  end

  local header = ('%s db %d · %s · %d keys%s · ? keys'):format(
    b.src.name,
    b.src.db or 0,
    b.pattern,
    #b.keys,
    b.truncated and '+' or ''
  )
  local lines = { header }
  local width = 0

  for _, k in ipairs(b.keys) do
    width = math.max(width, math.min(60, vim.fn.strdisplaywidth(k.name)))
  end

  for _, k in ipairs(b.keys) do
    table.insert(lines, ('%-' .. width .. 's  %-7s %s'):format(k.name, k.type or '…', ttl_text(k.ttl)))
  end

  vim.bo[b.buf].modifiable = true
  vim.api.nvim_buf_set_lines(b.buf, 0, -1, false, lines)
  vim.bo[b.buf].modifiable = false
  vim.api.nvim_buf_clear_namespace(b.buf, ns, 0, -1)
  vim.api.nvim_buf_set_extmark(b.buf, ns, 0, 0, { end_col = #header, hl_group = 'Title' })

  for i = 2, #lines do
    local col = #b.keys[i - 1].name < width and width or #b.keys[i - 1].name
    pcall(vim.api.nvim_buf_set_extmark, b.buf, ns, i - 1, col, { end_col = #lines[i], hl_group = 'Comment' })
  end
end

---Loads keys, then their types and TTLs in one pipelined batch.
---@param b java-tools.db.RedisBrowser
local function reload(b)
  b.keys = {}
  render(b)

  redis.scan(b.src, b.pattern, config().redis_max_keys or MAX_KEYS, function(keys, err, truncated)
    if not keys then
      util.error('Redis: ' .. tostring(err))
      return
    end

    b.truncated = truncated
    b.keys = vim.tbl_map(function(k)
      return { name = k }
    end, keys)
    render(b)

    local left = #b.keys * 2

    if left == 0 then
      return
    end

    for _, k in ipairs(b.keys) do
      redis.call(b.src, { 'TYPE', k.name }, function(t)
        k.type = type(t) == 'string' and t or '?'
        left = left - 1

        if left == 0 then
          render(b)
        end
      end)
      redis.call(b.src, { 'TTL', k.name }, function(t)
        k.ttl = type(t) == 'number' and t or nil
        left = left - 1

        if left == 0 then
          render(b)
        end
      end)
    end
  end)
end

---@param b java-tools.db.RedisBrowser
---@return { name: string, type?: string }|nil
local function current(b)
  local row = vim.api.nvim_win_get_cursor(0)[1]
  return b.keys[row - 1]
end

local HELP = {
  '<CR>  show the value',
  '/     change the pattern',
  'r     reload',
  'dd    delete the key',
  'R     rename the key',
  't     set the TTL (-1 removes it)',
  'c     command console',
  'q     close',
}

---Opens the key browser of a Redis source.
---@param root string
---@param src java-tools.db.Source
function M.open(root, src)
  redis.connect(src, function(client, err)
    if not client then
      util.error(('Redis %s: %s'):format(src.name, err))
      return
    end

    vim.cmd('botright vertical 60split')
    local buf = vim.api.nvim_create_buf(false, true)
    vim.api.nvim_win_set_buf(0, buf)
    vim.bo[buf].bufhidden = 'wipe'
    vim.bo[buf].filetype = 'java-tools-redis'
    pcall(vim.api.nvim_buf_set_name, buf, 'java-tools://redis/' .. src.id)
    vim.wo.number = false
    vim.wo.cursorline = true
    vim.wo.wrap = false

    ---@type java-tools.db.RedisBrowser
    local b = { buf = buf, src = src, pattern = '*', keys = {}, truncated = false }

    local function map(lhs, fn, desc)
      vim.keymap.set('n', lhs, fn, { buffer = buf, nowait = true, desc = desc })
    end

    local function show()
      local k = current(b)

      if k then
        value.show_value(src, k.name, k.type or 'string')
      end
    end

    map('<CR>', show, 'Show value')
    map('<2-LeftMouse>', show, 'Show value')
    map('/', function()
      ui.prompt({ prompt = 'Pattern: ', default = b.pattern }, function(p)
        if p and p ~= '' then
          b.pattern = p
          reload(b)
        end
      end)
    end, 'Filter')
    map('r', function()
      reload(b)
    end, 'Reload')
    map('dd', function()
      local k = current(b)

      if not k then
        return
      end

      vim.ui.select({ 'Delete', 'Cancel' }, { prompt = 'Delete ' .. k.name .. '?' }, function(c)
        if c == 'Delete' then
          redis.call(src, { 'DEL', k.name }, function()
            reload(b)
          end)
        end
      end)
    end, 'Delete key')
    map('R', function()
      local k = current(b)

      if not k then
        return
      end

      ui.prompt({ prompt = 'Rename to: ', default = k.name }, function(new)
        if new and new ~= '' and new ~= k.name then
          redis.call(src, { 'RENAMENX', k.name, new }, function(r)
            if r == 0 then
              util.warn(new .. ' already exists')
            elseif type(r) == 'table' and r.err then
              util.error(r.err)
            end

            reload(b)
          end)
        end
      end)
    end, 'Rename key')
    map('t', function()
      local k = current(b)

      if not k then
        return
      end

      ui.prompt({ prompt = 'TTL in seconds (-1 for none): ', default = tostring(k.ttl or -1) }, function(v)
        local n = tonumber(v)

        if not n then
          return
        end

        redis.call(src, n < 0 and { 'PERSIST', k.name } or { 'EXPIRE', k.name, n }, function()
          reload(b)
        end)
      end)
    end, 'Set TTL')
    map('c', function()
      console.console(root, src)
    end, 'Console')
    map('q', '<cmd>close<cr>', 'Close')
    map('?', function()
      vim.lsp.util.open_floating_preview(HELP, 'text', { border = 'rounded', title = ' Redis ' })
    end, 'Help')

    reload(b)
  end)
end

return M
