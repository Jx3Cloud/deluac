---@mod java-tools.tools.flyway.schema.reader token readers
---
---@brief [[
---Small readers over the tokens of one statement: qualified names, balanced
---parentheses, name lists and display text.
---@brief ]]

local M = {}

---Reads a possibly qualified, possibly quoted name.
function M.read_name(st, i)
  local t = st[i]

  if not t or (t.t ~= 'ident' and t.t ~= 'quoted') then
    return nil, i
  end

  local name = t.v
  i = i + 1

  while st[i] and st[i].v == '.' and st[i + 1] and (st[i + 1].t == 'ident' or st[i + 1].t == 'quoted') do
    name = name .. '.' .. st[i + 1].v
    i = i + 2
  end

  return name, i
end

---Skips a balanced parenthesised group starting at `i`.
function M.skip_parens(st, i)
  local depth = 0

  while st[i] do
    if st[i].v == '(' then
      depth = depth + 1
    elseif st[i].v == ')' then
      depth = depth - 1

      if depth == 0 then
        return i + 1
      end
    end

    i = i + 1
  end

  return i
end

---Text of tokens i..j joined for display.
function M.join(st, i, j)
  local parts = {}

  for k = i, j do
    local t = st[k]

    if t then
      local v = t.t == 'string' and ("'" .. t.v .. "'") or t.v

      if #parts > 0 and not (t.v == '(' or t.v == ')' or t.v == ',' or parts[#parts] == '(') then
        parts[#parts + 1] = ' '
      end

      parts[#parts + 1] = v
    end
  end

  return table.concat(parts):lower()
end

---Names inside a parenthesised list at st[i] = '('.
function M.name_list(st, i)
  local names = {}
  local stop = M.skip_parens(st, i)

  for k = i + 1, stop - 2 do
    if (st[k].t == 'ident' or st[k].t == 'quoted') and (st[k - 1].v == '(' or st[k - 1].v == ',') then
      names[#names + 1] = st[k].v:lower()
    end
  end

  return names, stop
end

return M
