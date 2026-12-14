---@mod java-tools.tools.spring.openapi.yaml.encode YAML and JSON text

local order = require('java-tools.tools.spring.openapi.yaml.order')

local M = {}

local function needs_quotes(s)
  if s == '' then
    return true
  end

  if s:match('^[%s]') or s:match('[%s]$') then
    return true
  end

  if s:match('^[%-?:,%[%]{}#&*!|>\'"%%@`]') then
    return true
  end

  if s:find(': ', 1, true) or s:find(' #', 1, true) or s:match(':$') or s:find('\n', 1, true) then
    return true
  end

  local lower = s:lower()

  if
    lower == 'true'
    or lower == 'false'
    or lower == 'null'
    or lower == 'yes'
    or lower == 'no'
    or lower == '~'
    or lower == 'on'
    or lower == 'off'
  then
    return true
  end

  if tonumber(s) or s:match('^%d+[%d._:-]*$') then
    return true
  end

  return false
end

local function quote(s)
  return '"' .. s:gsub('\\', '\\\\'):gsub('"', '\\"'):gsub('\n', '\\n'):gsub('\t', '\\t') .. '"'
end

local function scalar(v)
  if v == vim.NIL or v == nil then
    return 'null'
  elseif type(v) == 'boolean' then
    return tostring(v)
  elseif type(v) == 'number' then
    if v == math.floor(v) and math.abs(v) < 1e15 then
      return string.format('%d', v)
    end

    return tostring(v)
  end

  local s = tostring(v)

  return needs_quotes(s) and quote(s) or s
end

local function key_text(k)
  k = tostring(k)
  return needs_quotes(k) and quote(k) or k
end

local function is_empty_table(v)
  return type(v) == 'table' and next(v) == nil
end

local function emit(out, v, indent)
  local pad = string.rep('  ', indent)

  if order.is_list(v) then
    for _, item in ipairs(v) do
      if type(item) == 'table' and not is_empty_table(item) then
        if order.is_list(item) then
          out[#out + 1] = pad .. '-'
          emit(out, item, indent + 1)
        else
          -- The first key goes on the dash line.
          local sub = {}
          emit(sub, item, indent + 1)
          sub[1] = pad .. '- ' .. sub[1]:sub(#pad + 3)
          vim.list_extend(out, sub)
        end
      elseif type(item) == 'table' then
        out[#out + 1] = pad .. '- ' .. (getmetatable(item) == order.LIST_MT and '[]' or '{}')
      else
        out[#out + 1] = pad .. '- ' .. scalar(item)
      end
    end

    return
  end

  for _, k in ipairs(order.keys(v)) do
    local val = v[k]

    if type(val) == 'table' then
      if is_empty_table(val) then
        out[#out + 1] = pad .. key_text(k) .. ': ' .. (getmetatable(val) == order.LIST_MT and '[]' or '{}')
      else
        out[#out + 1] = pad .. key_text(k) .. ':'
        emit(out, val, order.is_list(val) and indent or indent + 1)
      end
    elseif type(val) == 'string' and val:find('\n', 1, true) then
      out[#out + 1] = pad .. key_text(k) .. ': |-'

      for _, l in ipairs(vim.split(val, '\n', { plain = true })) do
        out[#out + 1] = (l == '' and '' or (pad .. '  ' .. l))
      end
    else
      out[#out + 1] = pad .. key_text(k) .. ': ' .. scalar(val)
    end
  end
end

---YAML text of a value.
---@param v table
---@return string
function M.encode(v)
  local out = {}
  emit(out, v, 0)
  return table.concat(out, '\n') .. '\n'
end

local function json(v, indent, out)
  local pad = string.rep('  ', indent)

  if type(v) ~= 'table' then
    if v == nil or v == vim.NIL then
      out[#out + 1] = 'null'
    elseif type(v) == 'string' then
      out[#out + 1] = vim.json.encode(v)
    else
      out[#out + 1] = scalar(v)
    end

    return
  end

  if order.is_list(v) or (getmetatable(v) == order.LIST_MT) then
    if #v == 0 then
      out[#out + 1] = '[]'
      return
    end

    out[#out + 1] = '[\n'

    for i, item in ipairs(v) do
      out[#out + 1] = pad .. '  '
      json(item, indent + 1, out)
      out[#out + 1] = (i < #v and ',\n' or '\n')
    end

    out[#out + 1] = pad .. ']'
    return
  end

  local keys = order.keys(v)

  if #keys == 0 then
    out[#out + 1] = '{}'
    return
  end

  out[#out + 1] = '{\n'

  for i, k in ipairs(keys) do
    out[#out + 1] = pad .. '  ' .. vim.json.encode(tostring(k)) .. ': '
    json(v[k], indent + 1, out)
    out[#out + 1] = (i < #keys and ',\n' or '\n')
  end

  out[#out + 1] = pad .. '}'
end

---Pretty JSON text of a value, in the same key order as the YAML.
---@param v table
---@return string
function M.encode_json(v)
  local out = {}
  json(v, 0, out)
  return table.concat(out) .. '\n'
end

return M
