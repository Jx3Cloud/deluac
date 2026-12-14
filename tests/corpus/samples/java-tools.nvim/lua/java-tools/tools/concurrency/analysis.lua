---@mod java-tools.tools.concurrency.analysis one file read for the rules
---
---@brief [[
---Tokens of a Java file with the questions the concurrency rules ask: where a group
---closes, what the arguments of a call are, which statement a token is in, whether it
---sits in a try-with-resources header, and what type a name was declared with.
---
---Everything is computed once per file and per question, so a rule that finds nothing
---costs a pass over the tokens.
---@brief ]]

local scanner = require('java-tools.java.scanner')

local M = {}

---@class java-tools.concurrency.File
---@field text string
---@field lines string[]
---@field path string
---@field root string
---@field toks java-tools.java.Token[]
---@field starts integer[]
---@field major integer|nil Java major of the project.
---@field project java-tools.Project
---@field stamp string Stamp of the project when the file was made.
---@field shared table The server context, which carries the scan other providers share.
local File = {}
File.__index = File

local OPENERS = { ['('] = ')', ['{'] = '}', ['['] = ']' }
local CLOSERS = { [')'] = '(', ['}'] = '{', [']'] = '[' }

---@param ctx {
---  text: string,
---  lines: string[],
---  path: string,
---  root: string,
---  tokens?: java-tools.java.Token[],
---  starts?: integer[],
---  scan?: java-tools.java.File
---}
---@return java-tools.concurrency.File
function M.new(ctx)
  local project = require('java-tools.core.project').get(ctx.root)
  local record = ctx.buf and ctx.tick and require('java-tools.java.analysis').of(ctx.buf, ctx.text, ctx.tick)
  local shared = record and record.file

  -- Concurrency and modern Java read the same text. What one finds out about it, the
  -- pairs of brackets and the identifiers, the other reuses.
  if shared and shared.stamp == project.stamp then
    return shared
  end

  local self = setmetatable({
    text = ctx.text,
    lines = ctx.lines,
    path = ctx.path,
    root = ctx.root,
    toks = ctx.tokens or scanner.tokenize(ctx.text),
    starts = ctx.starts or scanner.line_starts(ctx.text),
    shared = ctx,
    major = require('java-tools.core.version').java(project.java_version),
    project = project,
    stamp = project.stamp,
  }, File)

  if record then
    record.file = self
  end

  return self
end

---Whether token `i` is the identifier or operator `v`.
---@param i integer
---@param v string
---@return boolean
function File:is(i, v)
  local t = self.toks[i]
  return t ~= nil and t.v == v and (t.t == 'ident' or t.t == 'op')
end

---Whether the tokens from `i` are exactly `...`.
---@param i integer
---@param ... string
---@return boolean
function File:seq(i, ...)
  for k, v in ipairs { ... } do
    if not self:is(i + k - 1, v) then
      return false
    end
  end

  return true
end

---The identifier at token `i`, or nil.
---@param i integer
---@return string|nil
function File:name(i)
  local t = self.toks[i]
  return t and t.t == 'ident' and t.v or nil
end

---Index of the token that closes the group opened at `i`, and the other way round.
---@param i integer
---@return integer|nil
function File:pair(i)
  if not self.pairs then
    local pairs, stack = {}, {}

    for k, t in ipairs(self.toks) do
      if t.t == 'op' then
        if OPENERS[t.v] then
          stack[#stack + 1] = k
        elseif CLOSERS[t.v] and #stack > 0 and self.toks[stack[#stack]].v == CLOSERS[t.v] then
          local open = table.remove(stack)
          pairs[open], pairs[k] = k, open
        end
      end
    end

    self.pairs = pairs
  end

  return self.pairs[i]
end

---Token ranges of the top-level arguments of the call whose `(` is token `open`.
---@param open integer
---@return { [1]: integer, [2]: integer }[]
function File:args(open)
  local close = self:pair(open)
  local out = {}

  if not close or close == open + 1 then
    return out
  end

  local first, i = open + 1, open + 1

  while i < close do
    local t = self.toks[i]

    if t.t == 'op' and OPENERS[t.v] and self:pair(i) then
      i = self:pair(i)
    elseif t.t == 'op' and t.v == ',' then
      out[#out + 1] = { first, i - 1 }
      first = i + 1
    elseif t.t == 'op' and t.v == '<' and self:generic_end(i) then
      i = self:generic_end(i)
    end

    i = i + 1
  end

  out[#out + 1] = { first, close - 1 }

  return out
end

---Index of the `>` that closes the type arguments opened at `i`, when what follows
---`<` looks like types.
---@param i integer
---@return integer|nil
function File:generic_end(i)
  local depth = 0

  for k = i, math.min(i + 40, #self.toks) do
    local t = self.toks[k]

    if t.t == 'op' then
      if t.v == '<' then
        depth = depth + 1
      elseif t.v == '>' then
        depth = depth - 1

        if depth == 0 then
          return k
        end
      elseif not (t.v == '.' or t.v == ',' or t.v == '?' or t.v == '[' or t.v == ']' or t.v == '&') then
        return nil
      end
    elseif t.t ~= 'ident' then
      return nil
    end
  end
end

---First and last token of the statement that holds token `i`, nested lambdas and
---blocks included.
---@param i integer
---@return integer first, integer last
function File:stmt(i)
  local first, last = i, i
  local k = i - 1

  while k >= 1 do
    local t = self.toks[k]

    if t.t == 'op' and (t.v == ')' or t.v == '}' or t.v == ']') and self:pair(k) then
      k = self:pair(k)
    elseif t.t == 'op' and (t.v == ';' or t.v == '{' or t.v == '}') then
      break
    else
      first = k
    end

    k = k - 1
  end

  k = i + 1

  while k <= #self.toks do
    local t = self.toks[k]

    if t.t == 'op' and (t.v == '(' or t.v == '{' or t.v == '[') and self:pair(k) then
      k = self:pair(k)
      last = k
    elseif t.t == 'op' and (t.v == ';' or t.v == '}' or t.v == ')') then
      last = k
      break
    else
      last = k
    end

    k = k + 1
  end

  return first, last
end

---Indexes of the `(` of every call or group around token `i`, innermost first.
---@param i integer
---@return integer[]
function File:enclosing_parens(i)
  local out, k = {}, i - 1

  while k >= 1 do
    local t = self.toks[k]

    if t.t == 'op' and (t.v == ')' or t.v == '}' or t.v == ']') and self:pair(k) then
      k = self:pair(k)
    elseif t.t == 'op' and t.v == '(' then
      out[#out + 1] = k
    end

    k = k - 1
  end

  return out
end

---Index of the `{` of the block that holds token `i`.
---@param i integer
---@return integer|nil
function File:block_open(i)
  local k = i - 1

  while k >= 1 do
    local t = self.toks[k]

    if t.t == 'op' and (t.v == ')' or t.v == '}' or t.v == ']') and self:pair(k) then
      k = self:pair(k)
    elseif t.t == 'op' and t.v == '{' then
      return k
    end

    k = k - 1
  end
end

---Whether token `i` is in the header of a try-with-resources.
---@param i integer
---@return boolean
function File:in_resources(i)
  local k = i - 1

  while k >= 1 do
    local t = self.toks[k]

    if t.t == 'op' and (t.v == ')' or t.v == ']' or t.v == '}') and self:pair(k) then
      if t.v == '}' then
        return false
      end

      k = self:pair(k)
    elseif t.t == 'op' and t.v == '(' then
      return self:is(k - 1, 'try')
    elseif t.t == 'op' and (t.v == '{' or t.v == '}') then
      return false
    end

    k = k - 1
  end

  return false
end

---A problem over tokens `a` to `b`, for the provider to turn into a diagnostic.
---@param a integer
---@param b integer
---@param severity integer
---@param code string
---@param message string
---@param fix? { title: string, edits: table[] }
---@return table
function File:problem(a, b, severity, code, message, fix)
  return { s = self.toks[a].s, e = self.toks[b].e, severity = severity, code = code, message = message, fix = fix }
end

---Offsets of tokens `a` to `b` as an edit that replaces them with `text`.
---@param a integer
---@param b integer
---@param text string
---@return table
function File:replace(a, b, text)
  return { s = self.toks[a].s, e = self.toks[b].e + 1, text = text }
end

---Source text of tokens `a` to `b`.
---@param a integer
---@param b integer
---@return string
function File:slice(a, b)
  return self.text:sub(self.toks[a].s, self.toks[b].e)
end

require('java-tools.tools.concurrency.declarations')(File)

M.ERROR, M.WARN, M.INFO, M.HINT = 1, 2, 3, 4

return M
