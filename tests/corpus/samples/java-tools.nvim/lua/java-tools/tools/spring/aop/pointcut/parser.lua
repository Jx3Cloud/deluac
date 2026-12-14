---@mod java-tools.tools.spring.aop.pointcut.parser pointcut parser
---
---@brief [[
---Turns a pointcut expression into a tree, or says where it's wrong. It knows the
---designators Spring AOP supports and complains about the other AspectJ ones.
---`&&`, `||` and `!` work, and so do `and`, `or` and `not`.
---
---A pointcut that doesn't parse gives one error with the exact span. The grammar
---follows
---https://docs.spring.io/spring-framework/reference/core/aop/ataspectj/pointcuts.html
---@brief ]]

local lexer = require('java-tools.tools.spring.aop.pointcut.lexer')
local designator = require('java-tools.tools.spring.aop.pointcut.designator')

local fail, unexpected, group, params = designator.fail, designator.unexpected, designator.group, designator.params

local M = {}

---@class java-tools.aop.Error
---@field s integer
---@field e integer
---@field message string

---@class java-tools.aop.Param
---@field dots boolean `..`
---@field pattern? java-tools.aop.TypePattern
---@field subtyped? java-tools.aop.TypePattern The same pattern with `+`, made when `args` needs it.

---@class java-tools.aop.Node
---@field k 'and'|'or'|'not'|'des'|'ref'
---@field s integer
---@field e integer
---@field name? string Designator or referenced pointcut.
---@field name_s? integer
---@field name_e? integer
---@field l? java-tools.aop.Node
---@field r? java-tools.aop.Node
---@field x? java-tools.aop.Node
---@field arg? java-tools.aop.TypePattern within, this, target and the annotation designators.
---@field params? java-tools.aop.Param[] execution, args and @args.
---@field mods? { name: string, negated: boolean }[]
---@field ret? java-tools.aop.TypePattern
---@field decl? java-tools.aop.TypePattern
---@field method? java-tools.aop.TypePattern
---@field throws? java-tools.aop.TypePattern[]
---@field bean? string
---@field args? string[] Names a pointcut reference passes.

M.DESIGNATORS = {
  'execution',
  'within',
  'this',
  'target',
  'args',
  '@annotation',
  '@within',
  '@target',
  '@args',
  'bean',
}

local KNOWN = {}

for _, d in ipairs(M.DESIGNATORS) do
  KNOWN[d] = true
end

local UNSUPPORTED = {
  call = true,
  get = true,
  set = true,
  initialization = true,
  preinitialization = true,
  staticinitialization = true,
  handler = true,
  adviceexecution = true,
  cflow = true,
  cflowbelow = true,
  ['if'] = true,
  withincode = true,
  ['@withincode'] = true,
}

local OPERATORS = { ['and'] = '&&', ['or'] = '||' }

-- What a pointcut may cost. Real ones are a line or two with a few levels of nesting.
local MAX_LENGTH = 10000
local MAX_DEPTH = 64

---@param text string
---@return java-tools.aop.Node|nil, java-tools.aop.Error|nil
function M.parse(text)
  if #text > MAX_LENGTH then
    return nil, { s = 1, e = #text, message = 'The pointcut is too long to check' }
  end

  local toks = lexer.lex(text)
  local p = 1
  local depth = 0

  local function peek()
    local t = toks[p]

    if t and t.k == 'word' and OPERATORS[t.v] then
      return { k = OPERATORS[t.v], v = t.v, s = t.s, e = t.e }
    end

    return t
  end

  local expr

  local function primary()
    local t = peek()

    if not t then
      fail(math.max(#text, 1), math.max(#text, 1), 'The pointcut ends where more was expected')
    end

    if depth >= MAX_DEPTH then
      fail(t.s, t.e, 'The pointcut is nested too deeply')
    end

    if t.k == '(' then
      local inside, close = group(toks, p)

      if #inside == 0 then
        fail(t.s, toks[close].e, 'Nothing between the parentheses')
      end

      local saved_toks, saved_p = toks, p
      toks, p = inside, 1
      depth = depth + 1
      local node = expr()
      depth = depth - 1

      if toks[p] then
        unexpected(toks[p])
      end

      toks, p = saved_toks, saved_p
      p = close + 1

      return node
    end

    if t.k == '!' or (t.k == 'word' and t.v == 'not') then
      p = p + 1
      depth = depth + 1
      local x = primary()
      depth = depth - 1

      return { k = 'not', s = t.s, e = x.e, x = x }
    end

    if t.k ~= 'word' then
      unexpected(t)
    end

    p = p + 1

    local open = toks[p]
    local base = { k = 'des', name = t.v, s = t.s, name_s = t.s, name_e = t.e }

    if UNSUPPORTED[t.v] then
      fail(t.s, t.e, ("Spring AOP doesn't support %s: it only advises method executions of Spring beans"):format(t.v))
    end

    if not open or open.k ~= '(' then
      fail(
        t.s,
        t.e,
        KNOWN[t.v] and ("'%s' needs parentheses"):format(t.v)
          or ("'%s' is neither a designator nor a pointcut name, which needs parentheses"):format(t.v)
      )
    end

    local inside, close = group(toks, p)
    base.e = toks[close].e
    p = close + 1

    for _, x in ipairs(inside) do
      if x.k == 'bad' and t.v ~= 'bean' then
        unexpected(x)
      end
    end

    if t.v == 'execution' then
      designator.execution(base, inside, open, toks[close])
    elseif t.v == 'args' or t.v == '@args' then
      base.params = params(inside, 1, #inside)
    elseif t.v == 'bean' then
      designator.bean(base, text, open, toks[close])
    elseif KNOWN[t.v] then
      return designator.typed(base, inside, open, toks[close])
    else
      if not t.v:match('^[%a_$][%w_$.]*$') then
        fail(t.s, t.e, ("'%s' is not a designator or a pointcut name"):format(t.v))
      end

      base.k, base.args = 'ref', {}

      for _, x in ipairs(inside) do
        if x.k == 'word' then
          base.args[#base.args + 1] = x.v
        elseif x.k ~= ',' then
          unexpected(x)
        end
      end
    end

    return base
  end

  local function conjunction()
    local l = primary()

    while peek() and peek().k == '&&' do
      p = p + 1
      local r = primary()
      l = { k = 'and', s = l.s, e = r.e, l = l, r = r }
    end

    return l
  end

  expr = function()
    local l = conjunction()

    while peek() and peek().k == '||' do
      p = p + 1
      local r = conjunction()
      l = { k = 'or', s = l.s, e = r.e, l = l, r = r }
    end

    return l
  end

  local ok, res = pcall(function()
    if #toks == 0 then
      fail(1, math.max(#text, 1), 'The pointcut is empty')
    end

    local node = expr()

    if toks[p] then
      unexpected(peek(), ("Unexpected '%s', expected && or ||"):format(toks[p].v))
    end

    return node
  end)

  if ok then
    return res, nil
  elseif type(res) == 'table' then
    return nil, res
  end

  error(res, 0)
end

---Calls `fn` on every node of a tree, parents first.
---@param node java-tools.aop.Node
---@param fn fun(node: java-tools.aop.Node)
function M.walk(node, fn)
  fn(node)

  for _, child in ipairs { node.l or false, node.r or false, node.x or false } do
    if child then
      M.walk(child, fn)
    end
  end
end

return M
