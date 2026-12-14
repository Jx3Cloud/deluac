---@mod java-tools.tools.ssr.engine.spans where a variable can end
---
---@brief [[
---Each variable kind proposes the token spans it could match, shortest first. Spans
---never cut a bracket pair in half, and expressions stop at operators that bind looser
---than they do, so `a && b == "x"` gives `b` to a variable before `==`.
---@brief ]]

local words = require('java-tools.tools.ssr.engine.words')

local KEYWORDS = words.KEYWORDS
local MODIFIERS = words.MODIFIERS
local PRIMITIVES = words.PRIMITIVES
local OPEN = words.OPEN
local CLOSE = words.CLOSE

local M = {}

---Pairs of brackets in a token list, both ways.
---@param toks java-tools.java.Token[]
---@return table<integer, integer>
function M.partners(toks)
  local partner = {}
  local stack = {}

  for i, t in ipairs(toks) do
    if t.t == 'op' then
      if OPEN[t.v] then
        stack[#stack + 1] = i
      elseif CLOSE[t.v] then
        -- Skip unbalanced closers in broken code instead of mispairing everything after.
        for k = #stack, 1, -1 do
          if OPEN[toks[stack[k]].v] == t.v then
            partner[stack[k]] = i
            partner[i] = stack[k]

            for _ = k, #stack do
              stack[#stack] = nil
            end

            break
          end
        end
      end
    end
  end

  return partner
end

---The `>` that closes generics opening at `i`, or nil when `<` is a comparison.
---@param toks java-tools.java.Token[]
---@param i integer
---@return integer|nil
local function generic_end(toks, i)
  local prev = toks[i - 1]

  if not prev or (prev.t ~= 'ident' and prev.v ~= '.') then
    return nil
  end

  local depth = 0

  for j = i, math.min(#toks, i + 60) do
    local t = toks[j]

    if t.v == '<' then
      depth = depth + 1
    elseif t.v == '>' then
      depth = depth - 1

      if depth == 0 then
        return j
      end
    elseif
      not (
        t.t == 'ident'
        or t.v == '.'
        or t.v == ','
        or t.v == '?'
        or t.v == '['
        or t.v == ']'
        or t.v == '&'
        or t.v == '@'
      )
    then
      return nil
    end
  end
end

---@class java-tools.ssr.Ctx
---@field toks java-tools.java.Token[]
---@field text string
---@field partner table<integer, integer>

---Whether token `i` is an assignment `=`, not part of `>=`.
local function is_assign(ctx, i)
  local t = ctx.toks[i]

  if t.v ~= '=' then
    return false
  end

  local p = ctx.toks[i - 1]

  return not (p and p.v == '>' and p.e + 1 == t.s)
end

local EXPR_STOP = {
  [';'] = true,
  [','] = true,
  ['=='] = true,
  ['!='] = true,
  ['&&'] = true,
  ['||'] = true,
  ['?'] = true,
  [':'] = true,
  ['->'] = true,
}

---Where a statement starting at or after `i` could end, as candidate span ends.
local function stmts_ends(ctx, i, v)
  local toks = ctx.toks
  local ends = {}
  local count = 0

  if v.min == 0 then
    ends[#ends + 1] = { e = i - 1, n = 0 }
  end

  local j = i

  while j <= #toks do
    local t = toks[j]

    if t.t == 'op' and CLOSE[t.v] then
      break
    end

    if t.t == 'op' and OPEN[t.v] then
      local p = ctx.partner[j]

      if not p then
        break
      end

      j = p

      -- A block ends a statement unless else, catch, finally or a `;` follows.
      local nxt = toks[j + 1]

      if
        t.v == '{'
        and not (
          nxt
          and (
            nxt.v == 'else'
            or nxt.v == 'catch'
            or nxt.v == 'finally'
            or nxt.v == ';'
            or nxt.v == ')'
            or nxt.v == ','
            or nxt.v == '.'
          )
        )
      then
        count = count + 1

        if count >= v.min and count <= v.max then
          ends[#ends + 1] = { e = j, n = count }
        end
      end
    elseif t.v == ';' then
      count = count + 1

      if count >= v.min and count <= v.max then
        ends[#ends + 1] = { e = j, n = count }
      end
    end

    if count >= v.max then
      break
    end

    j = j + 1
  end

  return ends
end

---Candidate span ends for an expression, list or `any` variable.
local function expr_ends(ctx, i, v)
  local toks = ctx.toks
  local ends = {}
  local list = v.max > 1
  local any = v.kind == 'any'
  local items = 1

  if v.min == 0 then
    ends[#ends + 1] = { e = i - 1, n = 0 }
  end

  local j = i

  while j <= #toks do
    local t = toks[j]

    if t.t == 'op' and CLOSE[t.v] then
      break
    end

    if not any then
      if t.t == 'ident' and KEYWORDS[t.v] then
        break
      end

      if t.t == 'op' and (EXPR_STOP[t.v] or is_assign(ctx, j)) then
        if t.v == ',' and list then
          if items >= v.max then
            break
          end

          items = items + 1
          j = j + 1

          goto continue
        end

        break
      end
    end

    if t.t == 'op' and OPEN[t.v] then
      local p = ctx.partner[j]

      if not p then
        break
      end

      j = p
    elseif t.v == '<' then
      j = generic_end(toks, j) or j
    end

    if items >= v.min then
      ends[#ends + 1] = { e = j, n = items }
    end

    j = j + 1

    ::continue::
  end

  return ends
end

---End of a type starting at `i`, or nil.
local function type_end(ctx, i)
  local toks = ctx.toks
  local t = toks[i]

  if not t or t.t ~= 'ident' or (KEYWORDS[t.v] or MODIFIERS[t.v]) then
    return nil
  end

  local j = i

  while toks[j + 1] and toks[j + 1].v == '.' and toks[j + 2] and toks[j + 2].t == 'ident' do
    j = j + 2
  end

  if toks[j + 1] and toks[j + 1].v == '<' then
    local g = generic_end(toks, j + 1)

    if g then
      j = g
    end
  end

  while toks[j + 1] and toks[j + 1].v == '[' and toks[j + 2] and toks[j + 2].v == ']' do
    j = j + 2
  end

  if toks[j + 1] and toks[j + 1].v == '...' then
    j = j + 1
  end

  return j
end

---Every place variable `v` could end when it starts at token `i`, shortest first.
---@param ctx java-tools.ssr.Ctx
---@param v java-tools.ssr.Var
---@param i integer
---@return { e: integer, n: integer }[]
function M.candidates(ctx, v, i)
  local toks = ctx.toks
  local t = toks[i]

  if v.kind == 'ident' then
    if t and t.t == 'ident' and not KEYWORDS[t.v] and not MODIFIERS[t.v] then
      return { { e = i, n = 1 } }
    end

    return v.min == 0 and { { e = i - 1, n = 0 } } or {}
  elseif v.kind == 'type' then
    local e = t and (PRIMITIVES[t.v] and i or type_end(ctx, i))

    if e then
      while toks[e + 1] and toks[e + 1].v == '[' and toks[e + 2] and toks[e + 2].v == ']' do
        e = e + 2
      end

      return { { e = e, n = 1 } }
    end

    return v.min == 0 and { { e = i - 1, n = 0 } } or {}
  elseif v.kind == 'mods' then
    local j = i

    while toks[j] and toks[j].t == 'ident' and MODIFIERS[toks[j].v] do
      j = j + 1
    end

    local n = j - i

    if n < v.min or n > v.max then
      return {}
    end

    return { { e = j - 1, n = n } }
  elseif v.kind == 'stmts' then
    return stmts_ends(ctx, i, v)
  end

  return expr_ends(ctx, i, v)
end

return M
