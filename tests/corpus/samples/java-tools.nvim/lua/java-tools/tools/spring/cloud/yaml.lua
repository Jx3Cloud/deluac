---@mod java-tools.tools.spring.cloud.yaml config lines with their keys
---
---@brief [[
---Walks application.yml or application.properties and gives each line its full
---Spring key, list items included as `[n]` the way Spring binds them:
---`spring.cloud.gateway.routes[0].predicates[1]`. Line numbers are kept, so
---completion knows where the cursor is and diagnostics land on the right line.
---@brief ]]

local M = {}

---@class java-tools.cloud.ConfigLine
---@field row integer 0-based
---@field key string Full key.
---@field value string|nil Scalar value, without quotes or comments.
---@field value_col integer 0-based byte column where the value starts.

---@param v string
---@return string
local function scalar(v)
  v = v:gsub('%s+#.*$', '')
  v = vim.trim(v)

  return (v:gsub('^"(.*)"$', '%1'):gsub("^'(.*)'$", '%1'))
end

---Splits `key: value` at the colon that ends the key.
---@param body string
---@return string|nil key, string|nil value, integer|nil value_offset
local function mapping(body)
  local key, sep = body:match('^([%w%-_.%[%]]+)%s*():')

  if not key then
    key, sep = body:match('^"([^"]+)"%s*():')
  end

  if not key then
    return nil
  end

  local rest = body:sub(sep + 1)
  local spaces = #rest:match('^(%s*)')

  return key, rest:sub(spaces + 1), sep + spaces
end

---Every line of a YAML file that holds a key or a list item.
---@param lines string[]
---@return java-tools.cloud.ConfigLine[]
function M.walk_yaml(lines)
  local out = {}
  ---@type { indent: integer, key: string, item?: boolean }[]
  local stack = {}
  local counts = {} ---@type table<string, integer>

  -- Frames a line at `indent` closes. A list item may sit at the indent of its key.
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

  for i, raw in ipairs(lines) do
    local row = i - 1

    if raw:match('^%-%-%-') then
      stack, counts = {}, {}
    elseif raw:match('%S') and not raw:match('^%s*#') then
      local indent = #raw:match('^(%s*)')
      local body = raw:sub(indent + 1)
      local item = body:match('^%-%s+(.*)$') or (body == '-' and '' or nil)

      if item then
        local p = parent(indent, true)
        local n = counts[p] or 0
        counts[p] = n + 1
        local key = p .. '[' .. n .. ']'
        local item_col = indent + (#body - #item)
        table.insert(stack, { indent = indent, key = key, item = true })
        local k, v, off = mapping(item)

        if k then
          local full = key .. '.' .. k
          table.insert(out, { row = row, key = full, value = v ~= '' and scalar(v) or nil, value_col = item_col + off })

          if v == '' then
            table.insert(stack, { indent = indent + 2, key = full })
          end
        else
          table.insert(out, { row = row, key = key, value = scalar(item), value_col = item_col })
        end
      else
        local k, v, off = mapping(body)

        if k then
          local full = join(parent(indent, false), k)
          table.insert(out, { row = row, key = full, value = v ~= '' and scalar(v) or nil, value_col = indent + off })

          if v == '' then
            table.insert(stack, { indent = indent, key = full })
          end
        end
      end
    end
  end

  return out
end

---Every `key=value` line of a properties file.
---@param lines string[]
---@return java-tools.cloud.ConfigLine[]
function M.walk_properties(lines)
  local out = {}

  for i, raw in ipairs(lines) do
    local indent = #raw:match('^(%s*)')
    local key, sep = raw:match('^%s*([%w%-_.%[%]]+)%s*()[=:]')

    if key and not raw:match('^%s*[#!]') then
      local rest = raw:sub(sep + 1)
      local spaces = #rest:match('^(%s*)')
      table.insert(out, {
        row = i - 1,
        key = key,
        value = vim.trim(rest),
        value_col = sep + spaces,
      })
    elseif raw:match('^%s*[%w%-_.%[%]]+%s*$') then
      table.insert(out, { row = i - 1, key = vim.trim(raw), value = nil, value_col = indent + #vim.trim(raw) })
    end
  end

  return out
end

---The config lines of a buffer, by its filetype.
---@param ctx java-tools.server.Ctx
---@return java-tools.cloud.ConfigLine[]
function M.walk(ctx)
  if ctx.filetype == 'yaml' then
    return M.walk_yaml(ctx.lines)
  end

  return M.walk_properties(ctx.lines)
end

---The config line on a row, or nil.
---@param lines java-tools.cloud.ConfigLine[]
---@param row integer
---@return java-tools.cloud.ConfigLine|nil
function M.at(lines, row)
  for _, l in ipairs(lines) do
    if l.row == row then
      return l
    end
  end
end

return M
