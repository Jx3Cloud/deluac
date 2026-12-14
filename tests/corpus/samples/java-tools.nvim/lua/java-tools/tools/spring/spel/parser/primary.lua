---@mod java-tools.tools.spring.spel.parser.primary SpEL operands
---
---@brief [[
---The grammar rules for single operands: literals, names, calls and their arguments, `T()`
---types, `new`, parenthesised expressions and inline lists and maps. They are added to
---the parser object from `core`.
---@brief ]]

local lexer = require('java-tools.tools.spring.spel.lexer')
local Parser = require('java-tools.tools.spring.spel.parser.core')

---Arguments of a call after `(`, up to `)`. Records strings passed to a root function.
function Parser:args(fn)
  local count = 0

  if self:at(')') then
    self:next()
    return 0
  end

  while self:peek() do
    count = count + 1
    local first = self:peek()
    local before = self.i
    self:expression()

    -- A lone string literal is something a context may know, like a role name.
    if fn and first.t == 'str' and self.i == before + 1 then
      table.insert(self.out.strings, { fn = fn, index = count, tok = first })
    end

    if self:at(',') then
      self:next()
    else
      break
    end
  end

  self:expect(')', "Missing ')'")

  return count
end

---A qualified name inside T(...) or after new.
function Parser:qualified()
  local parts = {}
  local first = self:peek()

  while self:peek() and self:peek().t == 'ident' do
    table.insert(parts, self:next().v)

    if self:at('.') and self:peek(1) and self:peek(1).t == 'ident' then
      self:next()
    else
      break
    end
  end

  if #parts == 0 then
    self:error(first, 'Expected a type name')
  end

  return table.concat(parts, '.')
end

function Parser:primary()
  local t = self:peek()

  if not t then
    self:error(nil, 'Expression ends too early')
    return
  end

  if t.t == 'num' or t.t == 'placeholder' then
    self:next()

    if t.t == 'placeholder' and t.open then
      self:error(t, "Missing '}' for ${...}")
      self.unclosed = true
    end
  elseif t.t == 'str' then
    self:next()

    if t.open then
      self:error(t, 'String is not closed')
      self.unclosed = true
    end
  elseif t.t == 'bad' then
    self:next()
    self:error(t, ("Unexpected '%s'"):format(t.v))
  elseif t.t == 'var' then
    self:next()
    local name = { name = t.v, s = t.s, e = t.e }

    if self:at('(') then
      self:next()
      name.args = self:args(nil)
    end

    table.insert(self.out.vars, name)
  elseif t.t == 'bean' then
    self:next()
    table.insert(self.out.beans, { name = t.v, s = t.s, e = t.e })
  elseif t.t == 'op' and t.v == '(' then
    self:next()
    self:expression()
    self:expect(')', "Missing ')'")
  elseif t.t == 'op' and t.v == '{' then
    self:inline()
  elseif t.t == 'op' and t.v == '[' then
    -- An indexer on the root object, like Spring Data's ?#{[0]} for the first argument.
    self:next()
    self:expression()
    self:expect(']', "Missing ']'")
  elseif lexer.is_keyword(t, 'true') or lexer.is_keyword(t, 'false') or lexer.is_keyword(t, 'null') then
    self:next()
  elseif lexer.is_keyword(t, 'new') then
    self:next()
    self:qualified()

    if self:at('(') then
      self:next()
      self:args(nil)
    elseif self:at('[') then
      while self:at('[') do
        self:next()

        if not self:at(']') then
          self:expression()
        end

        self:expect(']', "Missing ']'")
      end

      if self:at('{') then
        self:inline()
      end
    end
  elseif t.t == 'ident' and t.v == 'T' and self:peek(1) and self:peek(1).t == 'op' and self:peek(1).v == '(' then
    self:next()
    self:next()
    self:qualified()

    while self:at('[') and self:peek(1) and self:peek(1).v == ']' do
      self:next()
      self:next()
    end

    self:expect(')', "Missing ')' after the type")
  elseif t.t == 'ident' and not lexer.KEYWORDS[t.v:lower()] then
    self:next()

    if self:at('(') then
      self:next()
      local count = self:args(self.scoped == 0 and t.v or nil)

      if self.scoped == 0 then
        table.insert(self.out.calls, { name = t.v, s = t.s, e = t.e, args = count })
      end
    elseif self.scoped == 0 then
      table.insert(self.out.props, { name = t.v, s = t.s, e = t.e })
    end
  else
    self:next()
    self:error(t, ("Unexpected '%s'"):format(t.v))
  end
end

---An inline list `{1, 2}` or map `{a: 1}`, or `{}` and `{:}`.
function Parser:inline()
  self:next()

  if self:at('}') then
    self:next()
    return
  end

  if self:at(':') and self:peek(1) and self:peek(1).v == '}' then
    self:next()
    self:next()
    return
  end

  while self:peek() do
    self:expression()

    if self:at(':') then
      self:next()
      self:expression()
    end

    if self:at(',') then
      self:next()
    else
      break
    end
  end

  self:expect('}', "Missing '}'")
end
