---@mod java-tools.tools.database.props.yaml YAML config files
---
---@brief [[
---Parses the block mappings, lists and scalars of Spring config YAML, one flat table
---per document.
---@brief ]]

local M = {}

---Strips a YAML comment and quotes from a scalar.
---@param s string
---@return string|nil
local function scalar(s)
  s = vim.trim(s)

  if s == '' or s == '~' or s == 'null' then
    return nil
  end

  local q = s:sub(1, 1)

  if q == '"' or q == "'" then
    local close = s:find(q, 2, true)

    if q == "'" then
      -- '' is an escaped quote in single-quoted YAML.
      local j = 2
      local buf = {}

      while j <= #s do
        local c = s:sub(j, j)

        if c == "'" then
          if s:sub(j + 1, j + 1) == "'" then
            table.insert(buf, "'")
            j = j + 2
          else
            break
          end
        else
          table.insert(buf, c)
          j = j + 1
        end
      end

      return table.concat(buf)
    end

    local inner = s:sub(2, (close or (#s + 1)) - 1)

    return (inner:gsub('\\n', '\n'):gsub('\\t', '\t'):gsub('\\"', '"'))
  end

  s = s:gsub('%s+#.*$', '')

  return s
end

---Parses YAML text into one flat table per document. Covers the block mappings,
---lists and scalars config files use, not the whole YAML language. Lists become
---`key[0]`, `key[1]`, as in Spring's relaxed binding.
---@param text string
---@return table<string, string>[]
function M.parse_yaml(text)
  local docs = {}
  local cur = {}
  ---@type { indent: integer, key: string, item?: boolean }[]
  local stack = {}
  local counts = {} ---@type table<string, integer>

  ---Pops frames that a line at `indent` closes and returns the parent path.
  ---A list item may sit at the same indent as its key, so it only closes deeper
  ---frames and earlier items at its own indent.
  local function parent(indent, is_item)
    while #stack > 0 do
      local top = stack[#stack]

      if top.indent > indent or (top.indent == indent and (not is_item or top.item)) then
        table.remove(stack)
      else
        break
      end
    end

    return stack[#stack] and stack[#stack].key or ''
  end

  local function join(a, b)
    return a == '' and b or (a .. '.' .. b)
  end

  local function mapping(body)
    local k, v = body:match('^([^:#]-)%s*:%s+(.*)$')

    if not k then
      k = body:match('^([^:#]-)%s*:%s*$')
    end

    if k and not k:match('^["\']') or (k and k:match('^(["\']).*%1$')) then
      return k:gsub('^["\'](.*)["\']$', '%1'), v
    end
  end

  for raw in (text .. '\n'):gmatch('(.-)\r?\n') do
    if raw:match('^%-%-%-') then
      table.insert(docs, cur)
      cur, stack, counts = {}, {}, {}
    elseif not raw:match('^%s*#') and raw:match('%S') then
      local indent = #raw:match('^(%s*)')
      local body = raw:sub(indent + 1)
      local item = body:match('^%-%s+(.*)$') or (body == '-' and '' or nil)

      if item then
        local p = parent(indent, true)
        local n = counts[p] or 0
        counts[p] = n + 1
        local key = p .. '[' .. n .. ']'
        -- The item's own keys sit two columns in, after "- ".
        table.insert(stack, { indent = indent, key = key, item = true })
        local k, v = mapping(item)

        if k then
          if v and v ~= '' and not v:match('^[|>]') then
            cur[key .. '.' .. k] = scalar(v)
          else
            table.insert(stack, { indent = indent + 2, key = key .. '.' .. k })
          end
        elseif item ~= '' then
          cur[key] = scalar(item)
        end
      else
        local k, v = mapping(body)

        if k then
          local key = join(parent(indent, false), k)

          if v and v ~= '' and not v:match('^[|>]') then
            cur[key] = scalar(v)
          else
            table.insert(stack, { indent = indent, key = key })
          end
        end
      end
    end
  end

  table.insert(docs, cur)

  return vim.tbl_filter(function(d)
    return next(d) ~= nil
  end, docs)
end

return M
