---@mod java-tools.tools.database.resp the Redis protocol
---
---@brief [[
---Encodes commands and decodes replies of RESP2 and RESP3, incrementally: feed bytes
---as they arrive and take complete replies out. Errors decode as `{ err = msg }`,
---nulls as `vim.NIL`, maps as Lua tables with a `__map` marker of ordered keys.
---@brief ]]

local M = {}

---Encodes a command as a RESP array of bulk strings.
---@param args (string|number)[]
---@return string
function M.encode(args)
  local parts = { '*' .. #args .. '\r\n' }

  for _, a in ipairs(args) do
    local s = tostring(a)
    table.insert(parts, '$' .. #s .. '\r\n' .. s .. '\r\n')
  end

  return table.concat(parts)
end

---Parses one reply at `pos`. Returns the value and the position after it, or nil
---when the buffer does not hold a whole reply yet.
---@param buf string
---@param pos integer
---@return any value, integer|nil next
local function parse(buf, pos)
  local eol = buf:find('\r\n', pos, true)

  if not eol then
    return nil, nil
  end

  local kind = buf:sub(pos, pos)
  local line = buf:sub(pos + 1, eol - 1)
  local after = eol + 2

  if kind == '+' then
    return line, after
  elseif kind == '-' or kind == '!' then
    if kind == '!' then
      local n = tonumber(line)

      if #buf < after + n + 1 then
        return nil, nil
      end

      return { err = buf:sub(after, after + n - 1) }, after + n + 2
    end

    return { err = line }, after
  elseif kind == ':' then
    return tonumber(line), after
  elseif kind == ',' then
    return tonumber(line) or line, after
  elseif kind == '#' then
    return line == 't', after
  elseif kind == '_' then
    return vim.NIL, after
  elseif kind == '(' then
    return line, after
  elseif kind == '$' or kind == '=' then
    local n = tonumber(line)

    if n < 0 then
      return vim.NIL, after
    end

    if #buf < after + n + 1 then
      return nil, nil
    end

    local s = buf:sub(after, after + n - 1)

    -- Verbatim strings start with a three letter format and a colon.
    if kind == '=' then
      s = s:sub(5)
    end

    return s, after + n + 2
  elseif kind == '*' or kind == '~' or kind == '>' or kind == '%' or kind == '|' then
    local n = tonumber(line)

    if n < 0 then
      return vim.NIL, after
    end

    local count = (kind == '%' or kind == '|') and n * 2 or n
    local items = {}
    local p = after

    for i = 1, count do
      local v, nxt = parse(buf, p)

      if nxt == nil then
        return nil, nil
      end

      items[i] = v
      p = nxt
    end

    if kind == '%' or kind == '|' then
      local map = { __map = {} }

      for i = 1, count, 2 do
        local k = tostring(items[i])
        map[k] = items[i + 1]
        table.insert(map.__map, k)
      end

      if kind == '|' then
        -- Attributes come before the reply they describe. Skip them.
        return parse(buf, p)
      end

      return map, p
    end

    return items, p
  end

  error('RESP: unexpected type byte ' .. vim.inspect(kind))
end

---An incremental decoder.
---@return { feed: fun(data: string): any[] }
function M.decoder()
  local buf = ''

  return {
    ---Adds bytes and returns every reply they complete.
    feed = function(data)
      buf = buf .. data
      local out = {}
      local pos = 1

      while pos <= #buf do
        local v, nxt = parse(buf, pos)

        if nxt == nil then
          break
        end

        table.insert(out, v == nil and vim.NIL or v)
        pos = nxt
      end

      buf = buf:sub(pos)

      return out
    end,
  }
end

---Splits a command line like redis-cli does: spaces separate, quotes group,
---backslash escapes work inside double quotes.
---@param line string
---@return string[]
function M.split_command(line)
  local args = {}
  local i, n = 1, #line

  while i <= n do
    local c = line:sub(i, i)

    if c:match('%s') then
      i = i + 1
    elseif c == '"' or c == "'" then
      local buf = {}
      i = i + 1

      while i <= n and line:sub(i, i) ~= c do
        local d = line:sub(i, i)

        if d == '\\' and c == '"' and i < n then
          local e = line:sub(i + 1, i + 1)
          table.insert(buf, ({ n = '\n', t = '\t', r = '\r' })[e] or e)
          i = i + 2
        else
          table.insert(buf, d)
          i = i + 1
        end
      end

      table.insert(args, table.concat(buf))
      i = i + 1
    else
      local s = i

      while i <= n and not line:sub(i, i):match('%s') do
        i = i + 1
      end

      table.insert(args, line:sub(s, i - 1))
    end
  end

  return args
end

---Formats a reply as lines, the way redis-cli shows it.
---@param v any
---@param indent? string
---@return string[]
function M.format(v, indent)
  indent = indent or ''

  if v == vim.NIL or v == nil then
    return { indent .. '(nil)' }
  end

  if type(v) == 'table' and v.err then
    return { indent .. '(error) ' .. v.err }
  end

  if type(v) == 'number' then
    return { indent .. '(integer) ' .. M.number(v) }
  end

  if type(v) == 'boolean' then
    return { indent .. (v and '(true)' or '(false)') }
  end

  if type(v) == 'string' then
    local lines = vim.split(v, '\n', { plain = true })
    lines[1] = indent .. '"' .. lines[1]
    lines[#lines] = lines[#lines] .. '"'
    return lines
  end

  local out = {}

  if v.__map then
    for i, k in ipairs(v.__map) do
      local sub = M.format(v[k], indent .. '   ')
      sub[1] = indent .. ('%d) %s => '):format(i, k) .. vim.trim(sub[1])
      vim.list_extend(out, sub)
    end
  else
    if #v == 0 then
      return { indent .. '(empty array)' }
    end

    for i, item in ipairs(v) do
      local sub = M.format(item, indent .. '   ')
      sub[1] = indent .. ('%d) '):format(i) .. vim.trim(sub[1])
      vim.list_extend(out, sub)
    end
  end

  return out
end

---@param n number
---@return string
function M.number(n)
  if math.floor(n) == n and math.abs(n) < 2 ^ 53 then
    return ('%d'):format(n)
  end

  return tostring(n)
end

return M
