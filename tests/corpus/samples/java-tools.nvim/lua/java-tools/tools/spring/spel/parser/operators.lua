---@mod java-tools.tools.spring.spel.parser.operators SpEL operators
---
---@brief [[
---The grammar rules that combine operands: member access, selection and projection, unary
---and binary operators in their precedence order, the ternary and Elvis operators, and
---assignment. They are added to the parser object from `core`.
---@brief ]]

local Parser = require('java-tools.tools.spring.spel.parser.core')

local RELATIONAL = {
  ['=='] = true,
  ['!='] = true,
  ['<'] = true,
  ['<='] = true,
  ['>'] = true,
  ['>='] = true,
  eq = true,
  ne = true,
  lt = true,
  le = true,
  gt = true,
  ge = true,
  instanceof = true,
  matches = true,
  between = true,
}

function Parser:postfix()
  self:primary()

  while true do
    if self:at('.') or self:at('?.') then
      self:next()
      local name = self:peek()

      if name and name.t == 'ident' then
        self:next()

        if self:at('(') then
          self:next()
          self:args(nil)
        end
      else
        self:error(name, 'Expected a property or method name')
        return
      end
    elseif self:at('[') then
      self:next()
      self:expression()
      self:expect(']', "Missing ']'")
    elseif self:at('.?[') or self:at('.^[') or self:at('.$[') or self:at('.![') then
      -- Names inside refer to each element, not to the root object.
      self:next()
      self.scoped = self.scoped + 1
      self:expression()
      self.scoped = self.scoped - 1
      self:expect(']', "Missing ']'")
    elseif self:at('++') or self:at('--') then
      self:next()
    else
      return
    end
  end
end

function Parser:unary()
  if self:at('!') or self:at('-') or self:at('+') or self:at('++') or self:at('--') or self:at_word('not') then
    self:next()
    return self:nested(Parser.unary)
  end

  self:postfix()
end

function Parser:binary(ops, words, operand)
  operand(self)

  while true do
    local t = self:peek()
    local hit = t and ((t.t == 'op' and ops[t.v]) or (t.t == 'ident' and words[t.v:lower()]))

    if not hit then
      return
    end

    self:next()

    if not self:peek() then
      self:error(nil, ("Missing the right side of '%s'"):format(t.v))
      return
    end

    operand(self)
  end
end

function Parser:power()
  self:binary({ ['^'] = true }, {}, Parser.unary)
end

function Parser:multiplicative()
  self:binary({ ['*'] = true, ['/'] = true, ['%'] = true }, { div = true, mod = true }, Parser.power)
end

function Parser:additive()
  self:binary({ ['+'] = true, ['-'] = true }, {}, Parser.multiplicative)
end

function Parser:relational()
  self:additive()
  local t = self:peek()

  if t and ((t.t == 'op' and RELATIONAL[t.v]) or (t.t == 'ident' and RELATIONAL[t.v:lower()])) then
    self:next()

    if not self:peek() then
      self:error(nil, ("Missing the right side of '%s'"):format(t.v))
      return
    end

    self:additive()
  end
end

function Parser:logical_and()
  self:binary({ ['&&'] = true }, { ['and'] = true }, Parser.relational)
end

function Parser:logical_or()
  self:binary({ ['||'] = true }, { ['or'] = true }, Parser.logical_and)
end

function Parser:ternary()
  self:logical_or()

  if self:at('?') then
    self:next()
    self:expression()
    self:expect(':', "Missing ':' of the ternary")
    self:expression()
  elseif self:at('?:') then
    self:next()
    self:nested(Parser.ternary)
  end
end

function Parser:assignment()
  self:ternary()

  if self:at('=') then
    self:next()
    self:expression()
  end
end

function Parser:expression()
  self:nested(Parser.assignment)
end
