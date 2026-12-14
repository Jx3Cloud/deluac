---@mod java-tools.tools.ssr.engine.match matching templates against tokens
---
---@brief [[
---Backtracking over the spans each variable proposes, left to right. A repeated
---variable must match the same tokens again.
---@brief ]]

local scanner = require('java-tools.java.scanner')
local spans = require('java-tools.tools.ssr.engine.spans')

local M = {}

---Source text of tokens `s` to `e`, or '' for an empty span.
---@param ctx java-tools.ssr.Ctx
---@param s integer
---@param e integer
---@return string
function M.span_text(ctx, s, e)
  if e < s then
    return ''
  end

  return ctx.text:sub(ctx.toks[s].s, ctx.toks[e].e)
end

local function same_tokens(ctx, s1, e1, s2)
  local toks = ctx.toks

  for k = 0, e1 - s1 do
    local a, b = toks[s1 + k], toks[s2 + k]

    if not b or a.v ~= b.v or a.t ~= b.t then
      return false
    end
  end

  return true
end

local function lit_eq(a, b)
  return a.v == b.v and (a.t == b.t or (a.t == 'string' and b.t == 'text') or (a.t == 'text' and b.t == 'string'))
end

---Tries to match `pat` at token `start`.
---@param ctx java-tools.ssr.Ctx
---@param pat java-tools.ssr.Pattern
---@param start integer
---@return integer|nil last token, table<string, { s: integer, e: integer }> bindings
function M.match_at(ctx, pat, start)
  local toks = ctx.toks
  local items = pat.items
  local binds = {}

  local function m(pi, ti)
    local item = items[pi]

    if not item then
      return ti - 1
    end

    if item.lit then
      local t = toks[ti]

      if t and lit_eq(t, item.lit) then
        return m(pi + 1, ti + 1)
      end

      return nil
    end

    local v = item.var
    local bound = binds[v.name]

    if bound then
      local len = bound.e - bound.s

      if len < 0 then
        return m(pi + 1, ti)
      end

      if same_tokens(ctx, bound.s, bound.e, ti) then
        return m(pi + 1, ti + len + 1)
      end

      return nil
    end

    local next_lit = items[pi + 1] and items[pi + 1].lit

    local candidates = spans.candidates(ctx, v, ti)

    -- A template that ends in an expression takes all of it, `a + b` and not just `a`.
    if not items[pi + 1] and v.kind == 'expr' and v.max == 1 then
      candidates = vim.iter(candidates):rev():totable()
    end

    for _, c in ipairs(candidates) do
      local e = c.e
      local nt = toks[e + 1]

      if not next_lit or (nt and lit_eq(nt, next_lit)) then
        local ok = true

        if v.regex or v.notregex then
          local text = M.span_text(ctx, ti, e)

          if v.regex and not v.regex:match_str(text) then
            ok = false
          elseif v.notregex and v.notregex:match_str(text) then
            ok = false
          end
        end

        if ok then
          binds[v.name] = { s = ti, e = e }
          local r = m(pi + 1, e + 1)

          if r then
            return r
          end

          binds[v.name] = nil
        end
      end
    end

    return nil
  end

  local last = m(1, start)

  return last, binds
end

---@class java-tools.ssr.Match
---@field s integer first token
---@field e integer last token
---@field binds table<string, { s: integer, e: integer }>

---Every non-overlapping match of `pat` in a token context, leftmost first.
---@param ctx java-tools.ssr.Ctx
---@param pat java-tools.ssr.Pattern
---@return java-tools.ssr.Match[]
function M.find_all(ctx, pat)
  local toks = ctx.toks
  local first = pat.items[1]
  local out = {}
  local i = 1
  local n = #toks

  while i <= n do
    local t = toks[i]
    local try

    if first.lit then
      try = lit_eq(t, first.lit)
    else
      -- A variable first must not start in the middle of a member chain.
      local p = toks[i - 1]
      try = not (p and (p.v == '.' or p.v == '::'))
    end

    if try then
      local last, binds = M.match_at(ctx, pat, i)

      if last and last >= i then
        out[#out + 1] = { s = i, e = last, binds = binds }
        i = last + 1
      else
        i = i + 1
      end
    else
      i = i + 1
    end
  end

  return out
end

---Builds the matching context of a Java source text.
---@param text string
---@return java-tools.ssr.Ctx
function M.context(text)
  local toks = scanner.tokenize(text)
  return { toks = toks, text = text, partner = spans.partners(toks) }
end

return M
