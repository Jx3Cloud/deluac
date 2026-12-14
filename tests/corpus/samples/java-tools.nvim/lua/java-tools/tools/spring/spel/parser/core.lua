---@mod java-tools.tools.spring.spel.parser.core SpEL parser state
---
---@brief [[
---The parser object and the small operations every grammar rule uses: looking at tokens,
---moving on, recording an error and limiting the nesting depth. The rules themselves are
---added to this same table by the `primary` and `operators` modules.
---@brief ]]

local lexer = require('java-tools.tools.spring.spel.lexer')

local MAX_ERRORS = 50
local MAX_DEPTH = 64

local Parser = {}
Parser.__index = Parser

function Parser:peek(k)
  return self.toks[self.i + (k or 0)]
end

function Parser:next()
  local t = self.toks[self.i]
  self.i = self.i + 1
  return t
end

---Whether the next token is the operator `v`.
function Parser:at(v)
  local t = self:peek()
  return t ~= nil and t.t == 'op' and t.v == v
end

---Whether the next token is the textual operator `word` (any case).
function Parser:at_word(word)
  return lexer.is_keyword(self:peek(), word)
end

function Parser:error(tok, message)
  -- After a string or placeholder that never closes, the rest of the text is inside
  -- it, so any later error would only repeat the first.
  if self.unclosed then
    return
  end

  local last = self.toks[#self.toks]
  local s = tok and tok.s or (last and last.e + 1) or 1
  local e = tok and tok.e or s

  -- One error per position is enough, and fifty are more than anyone reads.
  if self.at_error[s] or #self.out.errors >= MAX_ERRORS then
    return
  end

  self.at_error[s] = true
  table.insert(self.out.errors, { s = s, e = e, message = message })
end

---Runs `parse` one level deeper. Past the limit the rest of the expression is given up
---on with an error, so a pile of `(` or `!` cannot overflow the stack.
---@param parse fun(self: table)
function Parser:nested(parse)
  if self.depth >= MAX_DEPTH then
    self:error(self:peek(), 'Expression is nested too deeply')
    self.i = #self.toks + 1
    self.unclosed = true

    return
  end

  self.depth = self.depth + 1
  parse(self)
  self.depth = self.depth - 1
end

function Parser:expect(v, message)
  if self:at(v) then
    return self:next()
  end

  self:error(self:peek(), message or ("Expected '" .. v .. "'"))
end

return Parser
