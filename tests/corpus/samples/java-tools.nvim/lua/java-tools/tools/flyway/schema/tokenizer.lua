---@mod java-tools.tools.flyway.schema.tokenizer SQL tokenizer
---
---@brief [[
---Splits SQL text into tokens and the tokens into statements. Forgiving and dialect
---agnostic: quoted names of every dialect, `$tag$` bodies and MySQL comments.
---@brief ]]

local M = {}

---@class java-tools.sql.Token
---@field t 'ident'|'quoted'|'string'|'number'|'op'|'param'
---@field v string
---@field u string Uppercased value, for keywords.
---@field s integer
---@field e integer

---Splits SQL into tokens, dropping whitespace and comments.
---@param text string
---@return java-tools.sql.Token[]
function M.tokenize(text)
  local toks = {}
  local n = #text
  local i = 1
  local byte, find, sub = string.byte, string.find, string.sub

  while i <= n do
    local c = byte(text, i)

    if c == 32 or c == 9 or c == 10 or c == 13 then
      local _, e = find(text, '^%s+', i)
      i = e + 1
    elseif c == 45 and byte(text, i + 1) == 45 then -- --
      local nl = find(text, '\n', i, true)
      i = nl and nl + 1 or n + 1
    elseif c == 35 then -- # MySQL comment
      local nl = find(text, '\n', i, true)
      i = nl and nl + 1 or n + 1
    elseif c == 47 and byte(text, i + 1) == 42 then
      local _, e = find(text, '*/', i + 2, true)
      i = e and e + 1 or n + 1
    elseif c == 39 then -- 'string' with '' escapes
      local j = i + 1

      while j <= n do
        if byte(text, j) == 39 then
          if byte(text, j + 1) == 39 then
            j = j + 2
          else
            break
          end
        else
          j = j + 1
        end
      end

      toks[#toks + 1] = { t = 'string', v = sub(text, i + 1, j - 1), u = '', s = i, e = math.min(j, n) }
      i = j + 1
    elseif c == 34 or c == 96 or c == 91 then -- "quoted" `quoted` [quoted]
      local close = c == 91 and ']' or string.char(c)
      local j = find(text, close, i + 1, true) or n + 1
      local v = sub(text, i + 1, j - 1)
      toks[#toks + 1] = { t = 'quoted', v = v, u = v:upper(), s = i, e = math.min(j, n) }
      i = j + 1
    elseif c == 36 and find(text, '^%$[%w_]*%$', i) then -- $tag$ ... $tag$ (Postgres bodies)
      local _, e = find(text, '^%$[%w_]*%$', i)
      local tag = sub(text, i, e)
      local close = find(text, tag, e + 1, true)
      local stop = close and (close + #tag - 1) or n
      toks[#toks + 1] = { t = 'string', v = sub(text, e + 1, (close or n + 1) - 1), u = '', s = i, e = stop }
      i = stop + 1
    elseif (c >= 65 and c <= 90) or (c >= 97 and c <= 122) or c == 95 or c >= 128 then
      local _, e = find(text, '^[%w_$\128-\255]+', i)
      local v = sub(text, i, e)
      toks[#toks + 1] = { t = 'ident', v = v, u = v:upper(), s = i, e = e }
      i = e + 1
    elseif c >= 48 and c <= 57 then
      local _, e = find(text, '^[%d.]+', i)
      toks[#toks + 1] = { t = 'number', v = sub(text, i, e), u = '', s = i, e = e }
      i = e + 1
    elseif c == 58 and find(text, '^:[%a_]', i) then -- :param
      local _, e = find(text, '^:[%w_]+', i)
      toks[#toks + 1] = { t = 'param', v = sub(text, i, e), u = '', s = i, e = e }
      i = e + 1
    elseif c == 63 and find(text, '^%?%d*', i) then -- ?1
      local _, e = find(text, '^%?%d*', i)
      toks[#toks + 1] = { t = 'param', v = sub(text, i, e), u = '', s = i, e = e }
      i = e + 1
    else
      local two = sub(text, i, i + 1)
      local v = (two == '::' or two == '<>' or two == '>=' or two == '<=' or two == '!=' or two == '||') and two
        or sub(text, i, i)
      toks[#toks + 1] = { t = 'op', v = v, u = v, s = i, e = i + #v - 1 }
      i = i + #v
    end
  end

  return toks
end

---Splits tokens into statements at top-level semicolons.
---@param toks java-tools.sql.Token[]
---@return java-tools.sql.Token[][]
function M.statements(toks)
  local out, cur = {}, {}
  local depth = 0
  local block = 0

  for _, t in ipairs(toks) do
    if t.t == 'op' and t.v == '(' then
      depth = depth + 1
    elseif t.t == 'op' and t.v == ')' then
      depth = math.max(0, depth - 1)
    elseif t.t == 'ident' and (t.u == 'BEGIN') then
      block = block + 1
    elseif t.t == 'ident' and t.u == 'END' and block > 0 then
      block = block - 1
    end

    if t.t == 'op' and t.v == ';' and depth == 0 and block == 0 then
      if #cur > 0 then
        out[#out + 1] = cur
      end

      cur = {}
    else
      cur[#cur + 1] = t
    end
  end

  if #cur > 0 then
    out[#out + 1] = cur
  end

  return out
end

return M
