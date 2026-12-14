---@mod java-tools.tools.spring.aop.pointcut.lexer pointcut tokens
---
---@brief [[
---Splits a pointcut expression into words, punctuation and the logical operators.
---A word is anything made of name characters and the wildcards `*`, `..` and `+`, so
---`com.shop..*Service+` stays in one piece. Generics in a pattern are kept inside the
---word. Positions are 1-based byte offsets into the expression.
---@brief ]]

local M = {}

---@class java-tools.aop.Token
---@field k 'word'|'('|')'|','|'!'|'&&'|'||'|'bad'
---@field v string
---@field s integer
---@field e integer

local WORD = '[%w_$.*+@%[%]?]'

---The end of a `<...>` group that starts at `open`, or nil when it never closes.
---@param text string
---@param open integer
---@return integer|nil
local function angle_end(text, open)
  local depth = 0

  for i = open, #text do
    local c = text:sub(i, i)

    if c == '<' then
      depth = depth + 1
    elseif c == '>' then
      depth = depth - 1

      if depth == 0 then
        return i
      end
    end
  end
end

---@param text string
---@return java-tools.aop.Token[]
function M.lex(text)
  local out = {}
  local i = 1

  while i <= #text do
    local c = text:sub(i, i)
    local two = text:sub(i, i + 1)

    if c:match('%s') then
      i = i + 1
    elseif two == '&&' or two == '||' then
      out[#out + 1] = { k = two, v = two, s = i, e = i + 1 }
      i = i + 2
    elseif c == '(' or c == ')' or c == ',' or c == '!' then
      out[#out + 1] = { k = c, v = c, s = i, e = i }
      i = i + 1
    elseif c:match(WORD) then
      local e = i

      while e < #text do
        local n = text:sub(e + 1, e + 1)

        if n:match(WORD) then
          e = e + 1
        elseif n == '<' and angle_end(text, e + 1) then
          e = angle_end(text, e + 1)
        else
          break
        end
      end

      out[#out + 1] = { k = 'word', v = text:sub(i, e), s = i, e = e }
      i = e + 1
    else
      out[#out + 1] = { k = 'bad', v = c, s = i, e = i }
      i = i + 1
    end
  end

  return out
end

return M
