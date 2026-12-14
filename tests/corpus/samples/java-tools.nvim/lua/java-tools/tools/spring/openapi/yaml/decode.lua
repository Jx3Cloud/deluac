---@mod java-tools.tools.spring.openapi.yaml.decode reading YAML
---
---@brief [[
---Reads the YAML OpenAPI files people write: block maps and lists, plain and quoted
---scalars, `|` and `>` blocks, flow `[a, b]` and `{a: b}`, comments. Anchors and tags
---are not supported.
---@brief ]]

local order = require('java-tools.tools.spring.openapi.yaml.order')

local M = {}

local function unquote(s)
  s = vim.trim(s)

  if s:match('^".*"$') then
    local inner = s:sub(2, -2)
    return (
      inner:gsub('\\(.)', function(c)
        return ({ n = '\n', t = '\t', ['"'] = '"', ['\\'] = '\\', ['/'] = '/' })[c] or c
      end)
    )
  elseif s:match("^'.*'$") then
    return (s:sub(2, -2):gsub("''", "'"))
  end

  return nil
end

local parse_flow

local function parse_scalar(s)
  s = vim.trim(s)

  local q = unquote(s)

  if q then
    return q
  end

  if s:sub(1, 1) == '[' or s:sub(1, 1) == '{' then
    local v = parse_flow(s, 1)
    return v
  end

  if s == '' or s == '~' or s == 'null' then
    return vim.NIL
  elseif s == 'true' then
    return true
  elseif s == 'false' then
    return false
  end

  local n = tonumber(s)

  if n and s:match('^[-+]?[%d.]+[eE]?[-+]?%d*$') then
    return n
  end

  return s
end

---Parses a flow collection starting at `i`. Returns the value and the next index.
parse_flow = function(s, i)
  local open = s:sub(i, i)
  local close = open == '[' and ']' or '}'
  local result = open == '[' and order.list() or order.map()
  i = i + 1

  local function skip()
    while s:sub(i, i):match('%s') do
      i = i + 1
    end
  end

  local function item()
    skip()
    local c = s:sub(i, i)

    if c == '[' or c == '{' then
      local v
      v, i = parse_flow(s, i)
      return v
    elseif c == '"' or c == "'" then
      local j = i + 1

      while j <= #s do
        local ch = s:sub(j, j)

        if ch == '\\' and c == '"' then
          j = j + 2
        elseif ch == c then
          break
        else
          j = j + 1
        end
      end

      local v = unquote(s:sub(i, j))
      i = j + 1
      return v
    else
      local j = i

      while j <= #s and not s:sub(j, j):match('[,%]}]') and not (open == '{' and s:sub(j, j + 1):match('^:%s')) do
        j = j + 1
      end

      local v = parse_scalar(s:sub(i, j - 1))
      i = j
      return v
    end
  end

  while i <= #s do
    skip()

    if s:sub(i, i) == close then
      return result, i + 1
    end

    if open == '[' then
      result[#result + 1] = item()
    else
      local k = item()
      skip()

      if s:sub(i, i) == ':' then
        i = i + 1
      end

      result[tostring(k)] = item()
    end

    skip()

    if s:sub(i, i) == ',' then
      i = i + 1
    end
  end

  return result, i
end

---Strips a comment that is not inside quotes.
local function strip_comment(line)
  local in_s, in_d = false, false

  for i = 1, #line do
    local c = line:sub(i, i)

    if c == "'" and not in_d then
      in_s = not in_s
    elseif c == '"' and not in_s and line:sub(i - 1, i - 1) ~= '\\' then
      in_d = not in_d
    elseif c == '#' and not in_s and not in_d and (i == 1 or line:sub(i - 1, i - 1):match('%s')) then
      return line:sub(1, i - 1)
    end
  end

  return line
end

---Reads a YAML document.
---@param text string
---@return any value, string|nil err
function M.decode(text)
  local raw = vim.split(text:gsub('\r\n', '\n'), '\n', { plain = true })
  local lines = {}

  for i, l in ipairs(raw) do
    local stripped = strip_comment(l)

    if vim.trim(stripped) ~= '' and not stripped:match('^%-%-%-') and not stripped:match('^%.%.%.') then
      lines[#lines + 1] = { indent = #stripped:match('^ *'), text = vim.trim(stripped), raw = l, n = i }
    elseif vim.trim(l) == '' then
      -- Keep blank lines for block scalars.
      lines[#lines + 1] = { blank = true, raw = l, n = i }
    end
  end

  local pos = 1

  local function next_line()
    while lines[pos] and lines[pos].blank do
      pos = pos + 1
    end

    return lines[pos]
  end

  local parse_block

  local function block_scalar(style, indent)
    local parts = {}
    local block_indent

    while lines[pos] do
      local l = lines[pos]

      if l.blank then
        parts[#parts + 1] = ''
        pos = pos + 1
      else
        local ind = #l.raw:match('^ *')

        if ind <= indent then
          break
        end

        block_indent = block_indent or ind
        parts[#parts + 1] = l.raw:sub(block_indent + 1)
        pos = pos + 1
      end
    end

    while parts[#parts] == '' do
      parts[#parts] = nil
    end

    if style:sub(1, 1) == '>' then
      return table.concat(parts, ' ')
    end

    return table.concat(parts, '\n')
  end

  local function value_after(rest, indent)
    rest = vim.trim(rest)

    if rest == '' then
      local nl = next_line()

      if nl and (nl.indent > indent or (nl.indent == indent and nl.text:match('^%- ') or nl.text == '-')) then
        return parse_block(nl.indent)
      end

      return vim.NIL
    elseif rest:match('^[|>][-+]?$') then
      return block_scalar(rest, indent)
    end

    return parse_scalar(rest)
  end

  parse_block = function(indent)
    local first = next_line()

    if not first then
      return vim.NIL
    end

    if first.text:match('^%-%s') or first.text == '-' then
      local list = order.list()

      while true do
        local l = next_line()

        if not l or l.indent ~= indent or not (l.text:match('^%-%s') or l.text == '-') then
          break
        end

        local rest = l.text:sub(2)
        local inner = #rest:match('^ *')
        rest = vim.trim(rest)

        if rest == '' then
          pos = pos + 1
          list[#list + 1] = value_after('', indent)
        elseif rest:match('^[^%s"\'%[{][^:]*:%s') or rest:match('^[^%s"\'%[{][^:]*:$') or rest:match('^"[^"]*":') then
          -- A map that starts on the dash line: treat the rest as indented further.
          l.text = rest
          l.indent = indent + 1 + inner
          list[#list + 1] = parse_block(l.indent)
        else
          pos = pos + 1
          list[#list + 1] = parse_scalar(rest)
        end
      end

      return list
    end

    local map = order.map()

    while true do
      local l = next_line()

      if not l or l.indent ~= indent then
        break
      end

      local key, rest

      if l.text:sub(1, 1) == '"' or l.text:sub(1, 1) == "'" then
        local q = l.text:sub(1, 1)
        local close = l.text:find(q, 2, true)
        key = unquote(l.text:sub(1, close))
        rest = l.text:sub(close + 1):match('^%s*:(.*)$')
      else
        key, rest = l.text:match('^([^:]-)%s*:%s+(.*)$')

        if not key then
          key = l.text:match('^([^:]-)%s*:$')
          rest = ''
        end
      end

      if not key or rest == nil then
        error(('line %d: cannot read %q'):format(l.n, l.text))
      end

      pos = pos + 1
      map[key] = value_after(rest, indent)
    end

    return map
  end

  local ok, result = pcall(function()
    local first = next_line()
    return first and parse_block(first.indent) or order.map()
  end)

  if not ok then
    return nil, tostring(result)
  end

  return result
end

return M
