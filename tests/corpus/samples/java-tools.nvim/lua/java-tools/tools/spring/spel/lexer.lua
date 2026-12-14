---@mod java-tools.tools.spring.spel.lexer SpEL tokens
---
---@brief [[
---Splits a Spring Expression Language expression into tokens with their offsets,
---following the Spring Framework reference:
---https://docs.spring.io/spring-framework/reference/core/expressions/language-ref.html
---
---The text is raw Java source, so a double quote may arrive escaped as `\"`. Both count
---as a quote, and offsets stay those of the source.
---@brief ]]

local M = {}

---@class java-tools.spel.Token
---@field t 'num'|'str'|'ident'|'var'|'bean'|'placeholder'|'op'|'bad'
---@field v string Name, operator or literal content.
---@field s integer 1-based offset of the first byte.
---@field e integer 1-based offset of the last byte.
---@field open? boolean A string or placeholder that never closes.
---@field w? integer Width of a string's quotes, 2 for an escaped Java quote.

-- Textual operators, which SpEL also accepts in upper case.
M.KEYWORDS = {
  ['and'] = true,
  ['or'] = true,
  ['not'] = true,
  ['eq'] = true,
  ['ne'] = true,
  ['lt'] = true,
  ['le'] = true,
  ['gt'] = true,
  ['ge'] = true,
  ['div'] = true,
  ['mod'] = true,
  ['matches'] = true,
  ['between'] = true,
  ['instanceof'] = true,
  ['new'] = true,
  ['true'] = true,
  ['false'] = true,
  ['null'] = true,
}

-- Longest first, so `.?[` wins over `.` and `?.` over `?`.
local OPS = {
  '.?[',
  '.^[',
  '.$[',
  '.![',
  '?.',
  '?:',
  '==',
  '!=',
  '<=',
  '>=',
  '&&',
  '||',
  '++',
  '--',
  '(',
  ')',
  '[',
  ']',
  '{',
  '}',
  ',',
  '.',
  '?',
  ':',
  '<',
  '>',
  '+',
  '-',
  '*',
  '/',
  '%',
  '^',
  '!',
  '=',
}

---Length of a quote at i: 1 for `'` or `"`, 2 for `\"`, else nil.
local function quote_at(text, i)
  local c = text:sub(i, i)

  if c == "'" or c == '"' then
    return c, 1
  elseif c == '\\' and text:sub(i + 1, i + 1) == '"' then
    return '"', 2
  end
end

---Reads a string literal starting at i. A doubled quote is an escaped quote inside it.
local function read_string(text, i, quote, width)
  local j = i + width
  local buf = {}

  while j <= #text do
    local q, w = quote_at(text, j)

    if q == quote then
      local q2, w2 = quote_at(text, j + w)

      if q2 == quote then
        buf[#buf + 1] = quote
        j = j + w + w2
      else
        return table.concat(buf), j + w - 1, false
      end
    else
      buf[#buf + 1] = text:sub(j, j)
      j = j + 1
    end
  end

  return table.concat(buf), #text, true
end

---Tokens of an expression.
---@param text string
---@return java-tools.spel.Token[]
function M.tokenize(text)
  local toks = {}
  local i = 1
  local n = #text

  while i <= n do
    local c = text:sub(i, i)
    local quote, width = quote_at(text, i)

    if c:match('%s') then
      i = i + 1
    elseif quote then
      local v, e, open = read_string(text, i, quote, width)
      toks[#toks + 1] = { t = 'str', v = v, s = i, e = e, open = open, w = width }
      i = e + 1
    elseif text:sub(i, i + 1) == '${' then
      local close = text:find('}', i + 2, true)
      local e = close or n
      toks[#toks + 1] =
        { t = 'placeholder', v = text:sub(i + 2, close and close - 1 or n), s = i, e = e, open = close == nil }
      i = e + 1
    elseif c:match('%d') then
      local s, e = text:find('^0[xX]%x+[lL]?', i)

      if not s then
        s, e = text:find('^%d+%.?%d*[eE]?[%+%-]?%d*[fFdDlL]?', i)
      end

      toks[#toks + 1] = { t = 'num', v = text:sub(s, e), s = s, e = e }
      i = e + 1
    elseif c == '#' or c == '@' or (c == '&' and text:sub(i + 1, i + 1) ~= '&') then
      local _, e = text:find('^[%w_$]*', i + 1)
      local kind = c == '#' and 'var' or 'bean'

      -- @'quoted bean name' and @bean.with.dots are rare. Plain names only.
      toks[#toks + 1] = { t = kind, v = text:sub(i + 1, e), s = i, e = math.max(e, i) }
      i = math.max(e, i) + 1
    elseif c:match('[%a_$]') then
      local _, e = text:find('^[%w_$]*', i)
      toks[#toks + 1] = { t = 'ident', v = text:sub(i, e), s = i, e = e }
      i = e + 1
    else
      local matched

      for _, op in ipairs(OPS) do
        if text:sub(i, i + #op - 1) == op then
          matched = op
          break
        end
      end

      if matched then
        toks[#toks + 1] = { t = 'op', v = matched, s = i, e = i + #matched - 1 }
        i = i + #matched
      else
        toks[#toks + 1] = { t = 'bad', v = c, s = i, e = i }
        i = i + 1
      end
    end
  end

  return toks
end

---Whether a token is a textual operator or literal keyword, in any case.
---@param tok java-tools.spel.Token|nil
---@param word? string
---@return boolean
function M.is_keyword(tok, word)
  if not tok or tok.t ~= 'ident' then
    return false
  end

  local lower = tok.v:lower()
  return M.KEYWORDS[lower] == true and (word == nil or lower == word)
end

return M
