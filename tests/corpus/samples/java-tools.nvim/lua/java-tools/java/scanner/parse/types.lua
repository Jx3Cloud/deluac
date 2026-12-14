---@mod java-tools.java.scanner.parse.types Type reference parser
---
---@brief [[
---Types as text, lists of them and the names of type parameters.
---@brief ]]

local cursor = require('java-tools.java.scanner.parse.cursor')
local annotations = require('java-tools.java.scanner.parse.annotations')

local is, qualified_name = cursor.is, cursor.qualified_name

local M = {}

---Names of the type parameters between `<` at token `from` and the token before `to`,
---so `<T extends Base<T>, ID>` gives T and ID.
---@param st java-tools.java.scanner.State
---@param from integer
---@param to integer
---@return string[]
function M.type_params(st, from, to)
  local toks = st.toks
  local names, depth = {}, 0

  for i = from, to - 1 do
    local t, before = toks[i], toks[i - 1]

    if t.t == 'op' and t.v == '<' then
      depth = depth + 1
    elseif t.t == 'op' and t.v == '>' then
      depth = depth - 1
    elseif depth == 1 and t.t == 'ident' and (before.v == '<' or before.v == ',') then
      names[#names + 1] = t.v
    end
  end

  return names
end

---A type as text: qualified name, type arguments, arrays and varargs.
---@param st java-tools.java.scanner.State
---@return string|nil
local function parse_type(st)
  local toks, n = st.toks, st.n
  local parts = {}

  -- Annotations on the type itself, like @NonNull String.
  while is(st, '@') do
    st.p = st.p + 1
    annotations.annotation(st)
  end

  if not (toks[st.p] and toks[st.p].t == 'ident') then
    return nil
  end

  parts[#parts + 1] = qualified_name(st)

  if is(st, '<') then
    local p = st.p
    local depth = 0
    local prev

    while p <= n do
      local t = toks[p]

      if t.v == '<' and t.t == 'op' then
        depth = depth + 1
      elseif t.v == '>' and t.t == 'op' then
        depth = depth - 1
      elseif t.t == 'op' and (t.v == ';' or t.v == '{' or t.v == '(' or t.v == ')' or t.v == '=') then
        break
      end

      if t.t == 'ident' and prev and prev.t == 'ident' then
        parts[#parts + 1] = ' '
      end

      parts[#parts + 1] = t.v

      if t.v == ',' then
        parts[#parts + 1] = ' '
      end

      prev = t
      p = p + 1

      if depth == 0 then
        break
      end
    end

    st.p = p
  end

  while is(st, '[') and is(st, ']', 1) do
    parts[#parts + 1] = '[]'
    st.p = st.p + 2
  end

  if is(st, '...') then
    parts[#parts + 1] = '...'
    st.p = st.p + 1
  end

  -- A qualified generic like Map.Entry<K, V>.Inner
  if is(st, '.') and toks[st.p + 1] and toks[st.p + 1].t == 'ident' then
    st.p = st.p + 1
    local rest = parse_type(st)

    if rest then
      parts[#parts + 1] = '.' .. rest
    end
  end

  return table.concat(parts)
end

M.parse_type = parse_type

---Types separated by commas, like the ones after `implements` or `throws`.
---@param st java-tools.java.scanner.State
---@return string[]
function M.type_list(st)
  local list = {}

  repeat
    if is(st, ',') then
      st.p = st.p + 1
    end

    local t = parse_type(st)

    if t then
      list[#list + 1] = t
    else
      break
    end
  until not is(st, ',')

  return list
end

return M
