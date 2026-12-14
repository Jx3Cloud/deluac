---@mod java-tools.tools.database.props.resolve Property placeholders
---
---@brief [[
---Resolves `${NAME}` and `${NAME:default}` placeholders, nested ones too.
---@brief ]]

local M = {}

---Resolves `${NAME}` and `${NAME:default}` placeholders, nested ones too.
---@param value string
---@param lookup fun(name: string): string|nil
---@param depth? integer
---@return string
function M.resolve(value, lookup, depth)
  depth = depth or 0

  if depth > 10 or type(value) ~= 'string' or not value:find('${', 1, true) then
    return value
  end

  local out = {}
  local i = 1

  while i <= #value do
    local start = value:find('${', i, true)

    if not start then
      table.insert(out, value:sub(i))
      break
    end

    table.insert(out, value:sub(i, start - 1))

    -- Find the matching brace, counting nested placeholders.
    local level, j = 0, start

    while j <= #value do
      local two = value:sub(j, j + 1)

      if two == '${' then
        level = level + 1
        j = j + 2
      elseif value:sub(j, j) == '}' then
        level = level - 1

        if level == 0 then
          break
        end

        j = j + 1
      else
        j = j + 1
      end
    end

    local inner = value:sub(start + 2, j - 1)
    local name, default = inner, nil
    local colon = inner:find(':', 1, true)

    if colon then
      name, default = inner:sub(1, colon - 1), inner:sub(colon + 1)
    end

    local v = lookup(name)

    if v == nil then
      v = default ~= nil and M.resolve(default, lookup, depth + 1) or ('${' .. inner .. '}')
    else
      v = M.resolve(v, lookup, depth + 1)
    end

    table.insert(out, v)
    i = j + 1
  end

  return table.concat(out)
end

return M
