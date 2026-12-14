---@mod java-tools.tools.spring.security.rules authorization rules of a security configuration
---
---@brief [[
---Reads the rules inside authorizeHttpRequests, authorizeRequests and authorizeExchange
---in order, the way Spring Security tries them: each matcher call with the access call
---that follows it, like `.requestMatchers("/admin/**").hasRole("ADMIN")`. Both the
---lambda DSL and the older chained form are read.
---@brief ]]

local scanner = require('java-tools.java.scanner')

local M = {}

local BLOCKS = { authorizeHttpRequests = true, authorizeRequests = true, authorizeExchange = true }

-- Matcher calls, and whether they take path patterns.
local MATCHERS = {
  requestMatchers = 'paths',
  antMatchers = 'paths',
  mvcMatchers = 'paths',
  pathMatchers = 'paths',
  regexMatchers = 'regex',
  anyRequest = 'any',
  anyExchange = 'any',
}

---@class java-tools.security.Rule
---@field matcher java-tools.java.Token The matcher call's name.
---@field any boolean anyRequest() or anyExchange().
---@field patterns java-tools.java.Token[] String patterns passed to it.
---@field literal boolean Its arguments are only string patterns and an HttpMethod.
---@field http_method? string HttpMethod.X passed with the patterns.
---@field args_text string Its arguments as written.
---@field access? java-tools.java.Token The access call's name, like permitAll.
---@field access_args java-tools.java.Token[] String arguments of the access call.
---@field s integer Offset of the `.` before the matcher call: where the rule starts.
---@field e integer Offset of the last byte of the access call.

---@class java-tools.security.Block
---@field call java-tools.java.Token authorizeHttpRequests or another block call.
---@field rules java-tools.security.Rule[]

---Index of the `)` closing the `(` at `open`, or nil.
---@param toks java-tools.java.Token[]
---@param open integer
---@return integer|nil
function M.close(toks, open)
  local depth = 0

  for i = open, #toks do
    local v = toks[i].t == 'op' and toks[i].v

    if v == '(' then
      depth = depth + 1
    elseif v == ')' then
      depth = depth - 1

      if depth == 0 then
        return i
      end
    end
  end
end

---Where a chained block ends: the first `;` or `.and()` at its own depth.
---@param toks java-tools.java.Token[]
---@param from integer
local function chain_end(toks, from)
  local depth = 0

  for i = from, #toks do
    local t = toks[i]

    if t.t == 'op' and (t.v == '(' or t.v == '{') then
      depth = depth + 1
    elseif t.t == 'op' and (t.v == ')' or t.v == '}') then
      if depth == 0 then
        return i - 1
      end

      depth = depth - 1
    elseif depth == 0 and ((t.t == 'op' and t.v == ';') or (t.t == 'ident' and t.v == 'and')) then
      return i - 1
    end
  end

  return #toks
end

---Reads one matcher call and the access call after it.
---@param toks java-tools.java.Token[]
---@param text string
---@param j integer Index of the matcher name.
---@return java-tools.security.Rule|nil, integer next index
local function read_rule(toks, text, j)
  local open = j + 1
  local close = M.close(toks, open)

  if not close then
    return nil, j + 1
  end

  local kind = MATCHERS[toks[j].v]
  local rule = {
    matcher = toks[j],
    any = kind == 'any',
    patterns = {},
    literal = kind == 'paths' or kind == 'any',
    args_text = close > open + 1 and text:sub(toks[open + 1].s, toks[close - 1].e) or '',
    access_args = {},
    s = toks[j - 1].v == '.' and toks[j - 1].s or toks[j].s,
    e = toks[close].e,
  }

  local k = open + 1

  while k < close do
    local t = toks[k]

    if t.t == 'string' and kind == 'paths' then
      rule.patterns[#rule.patterns + 1] = t
    elseif t.t == 'ident' and t.v == 'HttpMethod' and toks[k + 1].v == '.' and toks[k + 2] then
      rule.http_method = toks[k + 2].v
      k = k + 2
    elseif not (t.t == 'op' and t.v == ',') then
      rule.literal = false
    end

    k = k + 1
  end

  local access = toks[close + 1] and toks[close + 1].v == '.' and toks[close + 2]
  local access_open = close + 3

  if access and access.t == 'ident' and toks[access_open] and toks[access_open].v == '(' then
    local access_close = M.close(toks, access_open)

    if access_close then
      rule.access = access
      rule.e = toks[access_close].e

      for a = access_open + 1, access_close - 1 do
        if toks[a].t == 'string' then
          rule.access_args[#rule.access_args + 1] = toks[a]
        end
      end

      return rule, access_close + 1
    end
  end

  return rule, close + 1
end

---Authorization blocks of a source file, each with its rules in order.
---@param text string
---@param toks? java-tools.java.Token[]
---@return java-tools.security.Block[]
function M.find(text, toks)
  toks = toks or scanner.tokenize(text)
  local out = {}
  local i = 1

  while i <= #toks do
    local t = toks[i]

    if t.t == 'ident' and BLOCKS[t.v] and toks[i + 1] and toks[i + 1].v == '(' then
      local close = M.close(toks, i + 1) or #toks
      local first, last

      if close == i + 2 then
        first, last = close + 1, chain_end(toks, close + 1)
      else
        first, last = i + 2, close - 1
      end

      local block = { call = t, rules = {} }
      local j = first

      while j <= last do
        local x = toks[j]

        if x.t == 'ident' and MATCHERS[x.v] and toks[j + 1] and toks[j + 1].v == '(' and toks[j - 1].v == '.' then
          local rule, next_j = read_rule(toks, text, j)
          block.rules[#block.rules + 1] = rule
          j = next_j
        else
          j = j + 1
        end
      end

      out[#out + 1] = block
      i = last + 1
    else
      i = i + 1
    end
  end

  return out
end

return M
