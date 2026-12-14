---@mod java-tools.tools.spring.spel.parser SpEL syntax
---
---@brief [[
---A recursive descent parser for the Spring Expression Language grammar of the
---Spring Framework reference: literals, properties, method calls, operators (symbolic
---and textual), ternary, Elvis `?:`, safe navigation `?.`, selection `.?[]` `.^[]` `.$[]`,
---projection `.![]`, `T()` types, `new`, inline lists and maps, `#variables`,
---`@bean` and `&factoryBean` references, and `${...}` placeholders.
---
---It doesn't build a tree. It collects what the checks, completion and hover need:
---names used on the root object, variables, beans, string arguments of root calls, and
---syntax errors, each with offsets.
---@brief ]]

local lexer = require('java-tools.tools.spring.spel.lexer')
local Parser = require('java-tools.tools.spring.spel.parser.core')

require('java-tools.tools.spring.spel.parser.primary')
require('java-tools.tools.spring.spel.parser.operators')

local M = {}

---@class java-tools.spel.Name
---@field name string
---@field s integer
---@field e integer
---@field args? integer Argument count, for calls.

---@class java-tools.spel.Arg
---@field fn string Root function the string is passed to.
---@field index integer 1-based position among the arguments.
---@field tok java-tools.spel.Token

---@class java-tools.spel.Parsed
---@field calls java-tools.spel.Name[] Calls on the root object, like `hasRole('A')`.
---@field props java-tools.spel.Name[] Properties of the root object, like `principal`.
---@field vars java-tools.spel.Name[] `#name` references.
---@field beans java-tools.spel.Name[] `@name` and `&name` references.
---@field strings java-tools.spel.Arg[] String literals passed straight to root calls.
---@field errors { s: integer, e: integer, message: string }[]
---@field tokens java-tools.spel.Token[]

-- What a parse may cost. Expressions in real code are a few hundred characters.
local MAX_LENGTH = 10000

---Parses an expression.
---@param text string
---@return java-tools.spel.Parsed
function M.parse(text)
  local out = { calls = {}, props = {}, vars = {}, beans = {}, strings = {}, errors = {}, tokens = {} }

  -- Not worth checking, and a lot to read through for what is most likely not an expression.
  if #text > MAX_LENGTH then
    return out
  end

  local toks = lexer.tokenize(text)
  out.tokens = toks
  local p = setmetatable({ toks = toks, i = 1, out = out, scoped = 0, depth = 0, at_error = {} }, Parser)

  if #toks == 0 then
    table.insert(out.errors, { s = 1, e = 1, message = 'Empty expression' })
    return out
  end

  p:expression()

  -- Keep going after a stray token, so names further on still get checked.
  while p:peek() do
    local t = p:next()
    p:error(t, ("Unexpected '%s'"):format(t.v))

    if p:peek() then
      p:expression()
    end
  end

  return out
end

return M
