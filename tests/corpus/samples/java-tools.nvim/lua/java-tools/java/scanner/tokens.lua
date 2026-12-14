---@mod java-tools.java.scanner.tokens Java tokenizer
---
---@brief [[
---Splits Java source into tokens with byte positions, and maps byte offsets to rows and
---columns. Comments are dropped, and string literals and text blocks keep their raw
---content.
---@brief ]]

local M = {}

local byte, sub, find = string.byte, string.sub, string.find

---@class java-tools.java.Token
---@field t 'ident'|'string'|'text'|'char'|'number'|'op'
---@field v string Identifier, operator, or raw string content.
---@field s integer 1-based byte offset of the token.
---@field e integer 1-based byte offset of its last byte.
---@field vs? integer For strings: offset of the first content byte.

local OPS3 = { ['...'] = true, ['>>>'] = false }
local OPS2 = { ['->'] = true, ['::'] = true, ['=='] = true, ['!='] = true, ['<='] = true, ['&&'] = true, ['||'] = true }

---Splits Java source into tokens, dropping whitespace and comments.
---@param text string
---@return java-tools.java.Token[]
function M.tokenize(text)
  local tokens = {}
  local n = #text
  local i = 1
  local count = 0

  while i <= n do
    local c = byte(text, i)

    if c == 32 or c == 9 or c == 10 or c == 13 or c == 12 then
      local _, e = find(text, '^[ \t\r\n\f]+', i)
      i = e + 1
    elseif c == 47 and byte(text, i + 1) == 47 then -- //
      local nl = find(text, '\n', i + 2, true)
      i = nl and nl + 1 or n + 1
    elseif c == 47 and byte(text, i + 1) == 42 then -- /*
      local _, e = find(text, '*/', i + 2, true)
      i = e and e + 1 or n + 1
    elseif c == 34 then -- "
      if sub(text, i, i + 2) == '"""' then
        -- Text block: content starts after the line break that follows the opening quotes.
        local start = find(text, '\n', i + 3, true)
        start = start and start + 1 or i + 3
        local j = start
        local close

        while true do
          local q = find(text, '"""', j, true)

          if not q then
            break
          end

          local bs = 0
          local k = q - 1

          while k >= start and byte(text, k) == 92 do
            bs = bs + 1
            k = k - 1
          end

          if bs % 2 == 0 then
            close = q
            break
          end

          j = q + 1
        end

        local e = close and close + 2 or n
        count = count + 1
        tokens[count] = { t = 'text', v = sub(text, start, (close or n + 1) - 1), s = i, e = e, vs = start }
        i = e + 1
      else
        local j = i + 1

        while j <= n do
          local b = byte(text, j)

          if b == 92 then
            j = j + 2
          elseif b == 34 or b == 10 then
            break
          else
            j = j + 1
          end
        end

        count = count + 1
        tokens[count] = { t = 'string', v = sub(text, i + 1, j - 1), s = i, e = math.min(j, n), vs = i + 1 }
        i = j + 1
      end
    elseif c == 39 then -- '
      local j = i + 1

      while j <= n do
        local b = byte(text, j)

        if b == 92 then
          j = j + 2
        elseif b == 39 or b == 10 then
          break
        else
          j = j + 1
        end
      end

      count = count + 1
      tokens[count] = { t = 'char', v = sub(text, i + 1, j - 1), s = i, e = j }
      i = j + 1
    elseif (c >= 65 and c <= 90) or (c >= 97 and c <= 122) or c == 95 or c == 36 or c >= 128 then
      local _, e = find(text, '^[%w_$\128-\255]+', i)
      count = count + 1
      tokens[count] = { t = 'ident', v = sub(text, i, e), s = i, e = e }
      i = e + 1
    elseif c >= 48 and c <= 57 then
      local _, e = find(text, '^[%w_.]+', i)
      count = count + 1
      tokens[count] = { t = 'number', v = sub(text, i, e), s = i, e = e }
      i = e + 1
    else
      local three = sub(text, i, i + 2)
      local two = sub(text, i, i + 1)
      local v

      if OPS3[three] then
        v = three
      elseif OPS2[two] then
        v = two
      else
        v = sub(text, i, i)
      end

      count = count + 1
      tokens[count] = { t = 'op', v = v, s = i, e = i + #v - 1 }
      i = i + #v
    end
  end

  return tokens
end

---Byte offsets where each line starts, for turning offsets into rows and columns.
---@param text string
---@return integer[]
function M.line_starts(text)
  local starts = { 1 }
  local i = 1

  while true do
    local nl = find(text, '\n', i, true)

    if not nl then
      break
    end

    starts[#starts + 1] = nl + 1
    i = nl + 1
  end

  return starts
end

---0-based row and byte column of a 1-based offset.
---@param starts integer[]
---@param pos integer
---@return integer row, integer col
function M.rc(starts, pos)
  local lo, hi = 1, #starts

  while lo < hi do
    local mid = math.floor((lo + hi + 1) / 2)

    if starts[mid] <= pos then
      lo = mid
    else
      hi = mid - 1
    end
  end

  return lo - 1, pos - starts[lo]
end

---1-based offset of a 0-based row and byte column.
---@param starts integer[]
---@param row integer
---@param col integer
---@return integer
function M.offset(starts, row, col)
  return (starts[row + 1] or starts[#starts]) + col
end

return M
