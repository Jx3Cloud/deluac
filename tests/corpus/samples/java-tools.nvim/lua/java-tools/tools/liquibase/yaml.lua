---@mod java-tools.tools.liquibase.yaml a small YAML reader
---
---@brief [[
---Reads the block-style YAML Liquibase changelogs use: mappings, sequences, quoted and
---plain scalars, `|` and `>` block scalars, and simple flow lists and maps.
---Anchors, tags and multi-line flow values are not supported.
---
---It also returns the row of every mapping and sequence and of every key, so the
---schema can point back at the changelog line that created a column.
---@brief ]]

local M = {}

-- How deep blocks may nest. A changelog goes a handful of levels, never dozens.
local MAX_DEPTH = 64

---@class java-tools.yaml.Rows
---@field _ integer 0-based row where the node starts.
---@field [string] integer Row of a key, for mappings.

---Rows of parsed nodes, keyed by the node table.
---@alias java-tools.yaml.RowMap table<table, java-tools.yaml.Rows>

---Drops trailing whitespace. A pattern like `%s+$` retries from every space of a long run
---of indentation, which is slow on a deeply indented line.
---@param s string
---@return string
local function rtrim(s)
  return s:sub(1, s:match('.*()%S') or 0)
end

---Strips a trailing comment outside quotes.
---@param s string
---@return string
local function strip_comment(s)
  local quote

  for i = 1, #s do
    local c = s:sub(i, i)

    if quote then
      if c == quote then
        quote = nil
      end
    elseif c == '"' or c == "'" then
      quote = c
    elseif c == '#' and (i == 1 or s:sub(i - 1, i - 1):match('%s')) then
      return rtrim(s:sub(1, i - 1))
    end
  end

  return rtrim(s)
end

---Splits a flow collection's inside on top-level commas.
---@param s string
---@return string[]
local function split_flow(s)
  local parts, depth, quote, start = {}, 0, nil, 1

  for i = 1, #s do
    local c = s:sub(i, i)

    if quote then
      if c == quote then
        quote = nil
      end
    elseif c == '"' or c == "'" then
      quote = c
    elseif c == '[' or c == '{' then
      depth = depth + 1
    elseif c == ']' or c == '}' then
      depth = depth - 1
    elseif c == ',' and depth == 0 then
      parts[#parts + 1] = vim.trim(s:sub(start, i - 1))
      start = i + 1
    end
  end

  local last = vim.trim(s:sub(start))

  if last ~= '' then
    parts[#parts + 1] = last
  end

  return parts
end

local scalar

---Finds the `:` that separates a key from its value, outside quotes.
---@param s string
---@return integer|nil
local function key_colon(s)
  local quote

  for i = 1, #s do
    local c = s:sub(i, i)

    if quote then
      if c == quote then
        quote = nil
      end
    elseif c == '"' or c == "'" then
      quote = c
    elseif c == ':' and (i == #s or s:sub(i + 1, i + 1):match('%s')) then
      return i
    end
  end
end

---Parses a scalar or a flow collection.
---@param s string
---@return any
scalar = function(s)
  s = vim.trim(s)

  if s == '' or s == '~' or s == 'null' or s == 'Null' or s == 'NULL' then
    return nil
  end

  local first = s:sub(1, 1)

  if first == '"' and s:sub(-1) == '"' and #s >= 2 then
    local inner = s:sub(2, -2)
    inner = inner:gsub('\\n', '\n'):gsub('\\t', '\t'):gsub('\\"', '"'):gsub('\\\\', '\\')
    return inner
  end

  if first == "'" and s:sub(-1) == "'" and #s >= 2 then
    return (s:sub(2, -2):gsub("''", "'"))
  end

  if first == '[' and s:sub(-1) == ']' then
    local list = {}

    for _, part in ipairs(split_flow(s:sub(2, -2))) do
      list[#list + 1] = scalar(part)
    end

    return list
  end

  if first == '{' and s:sub(-1) == '}' then
    local map = {}

    for _, part in ipairs(split_flow(s:sub(2, -2))) do
      local c = key_colon(part)

      if c then
        map[scalar(part:sub(1, c - 1))] = scalar(part:sub(c + 1))
      end
    end

    return map
  end

  if s == 'true' or s == 'True' or s == 'TRUE' then
    return true
  end

  if s == 'false' or s == 'False' or s == 'FALSE' then
    return false
  end

  return s
end

---Parses YAML text. Returns the first document, and the rows of its nodes. A document
---nested too deeply is not read, and the third result says so.
---@param text string
---@return any value, java-tools.yaml.RowMap rows, string|nil err
function M.parse(text)
  local raw = vim.split(text, '\n', { plain = true })
  local lines = {} ---@type { indent: integer, text: string, row: integer, raw: integer }[]

  for i, l in ipairs(raw) do
    l = l:gsub('\r$', '')
    local body = strip_comment(l)

    if body:match('%S') and not body:match('^%-%-%-') and not body:match('^%.%.%.%s*$') then
      local indent = #body:match('^%s*')
      lines[#lines + 1] = { indent = indent, text = body:sub(indent + 1), row = i - 1, raw = i }
    elseif body:match('^%-%-%-') and #lines > 0 then
      -- Only the first document counts.
      break
    end
  end

  local rows = {} ---@type java-tools.yaml.RowMap
  local parse_block
  local depth = 0
  local too_deep = false

  ---A block scalar after `key: |` that starts at raw line `from`, deeper than `indent`.
  local function block_scalar(style, from, indent)
    local out = {}
    local own

    for r = from, #raw do
      local l = raw[r]:gsub('\r$', '')

      if l:match('^%s*$') then
        out[#out + 1] = ''
      else
        local ind = #l:match('^%s*')

        if ind <= indent then
          break
        end

        own = own or ind
        out[#out + 1] = l:sub(own + 1)
      end
    end

    while #out > 0 and out[#out] == '' do
      out[#out] = nil
    end

    if style:sub(1, 1) == '>' then
      return table.concat(out, ' ')
    end

    return table.concat(out, '\n')
  end

  ---Index of the first prepared line after raw line `r`.
  local function next_after(r)
    for k, l in ipairs(lines) do
      if l.raw > r then
        return k
      end
    end

    return #lines + 1
  end

  ---Parses a mapping or a sequence whose lines start at `i` and sit at `indent`.
  ---@return any, integer next index
  local function parse_nested(i, indent)
    if depth >= MAX_DEPTH then
      too_deep = true

      return nil, #lines + 1
    end

    depth = depth + 1
    local value, next_i = parse_block(i, indent)
    depth = depth - 1

    return value, next_i
  end

  parse_block = function(i, indent)
    local line = lines[i]

    if not line then
      return nil, i
    end

    if line.text == '-' or line.text:match('^%- ') then
      local list = {}
      rows[list] = { _ = line.row }

      while lines[i] and lines[i].indent == indent and (lines[i].text == '-' or lines[i].text:match('^%- ')) do
        local cur = lines[i]
        local rest = cur.text == '-' and '' or cur.text:sub(3)
        local lead = #rest:match('^%s*')
        rest = rest:sub(lead + 1)

        if rest == '' then
          local nxt = lines[i + 1]

          if nxt and nxt.indent > indent then
            local v
            v, i = parse_nested(i + 1, nxt.indent)
            list[#list + 1] = v
          else
            list[#list + 1] = vim.NIL
            i = i + 1
          end
        elseif key_colon(rest) and not rest:match('^[%[{"\']') then
          -- `- key: value` starts a mapping at the column of `key`.
          local inner = indent + 2 + lead
          lines[i] = { indent = inner, text = rest, row = cur.row, raw = cur.raw }
          local v
          v, i = parse_nested(i, inner)
          list[#list + 1] = v
        else
          list[#list + 1] = scalar(rest)
          i = i + 1
        end
      end

      return list, i
    end

    local map = {}
    rows[map] = { _ = line.row }

    while lines[i] and lines[i].indent == indent and not (lines[i].text == '-' or lines[i].text:match('^%- ')) do
      local cur = lines[i]
      local c = key_colon(cur.text)

      if not c then
        -- A plain line where a key was expected: skip it.
        i = i + 1
      else
        local key = scalar(cur.text:sub(1, c - 1))
        local rest = vim.trim(cur.text:sub(c + 1))
        key = type(key) == 'string' and key or tostring(key)
        rows[map][key] = cur.row

        if rest:match('^[|>][%-+]?%d*$') then
          map[key] = block_scalar(rest, cur.raw + 1, indent)
          i = next_after(cur.raw)

          while lines[i] and lines[i].indent > indent do
            i = i + 1
          end
        elseif rest == '' then
          local nxt = lines[i + 1]

          if nxt and nxt.indent > indent then
            map[key], i = parse_nested(i + 1, nxt.indent)
          elseif nxt and nxt.indent == indent and (nxt.text == '-' or nxt.text:match('^%- ')) then
            map[key], i = parse_nested(i + 1, indent)
          else
            i = i + 1
          end
        else
          map[key] = scalar(rest)
          i = i + 1
        end
      end
    end

    return map, i
  end

  if #lines == 0 then
    return nil, rows
  end

  local value = parse_nested(1, lines[1].indent)

  if too_deep then
    return nil, rows, 'nested too deeply'
  end

  return value, rows
end

return M
