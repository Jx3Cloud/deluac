---@mod java-tools.java.scanner.parse.annotations Annotation parser
---
---@brief [[
---Annotations with their arguments, and the annotations and modifiers before a declaration.
---@brief ]]

local cursor = require('java-tools.java.scanner.parse.cursor')

local is, rowcol, qualified_name = cursor.is, cursor.rowcol, cursor.qualified_name

local M = {}

local MODIFIERS = {
  public = true,
  protected = true,
  private = true,
  static = true,
  final = true,
  abstract = true,
  native = true,
  synchronized = true,
  transient = true,
  volatile = true,
  strictfp = true,
  default = true,
  sealed = true,
  ['non-sealed'] = true,
}

-- How deep annotations may nest in each other, like `@A(@B(@C))`. Real code stops at a few.
local MAX_NESTING = 32

local parse_annotation
local parse_value

---An annotation or an array as a value, which may hold more of the same.
---@param st java-tools.java.scanner.State
---@return java-tools.java.Value
local function parse_group(st)
  if is(st, '@') then
    st.p = st.p + 1

    return { kind = 'annotation', value = parse_annotation(st) }
  end

  st.p = st.p + 1
  local items = {}

  while st.p <= st.n and not is(st, '}') do
    if is(st, ',') then
      st.p = st.p + 1
    else
      local before = st.p
      items[#items + 1] = parse_value(st)

      if st.p == before then
        st.p = st.p + 1
      end
    end
  end

  st.p = st.p + 1

  return { kind = 'array', value = items }
end

-- An annotation argument value, up to a `,` `)` or `}` at depth 0. Groups nested deeper
-- than a real program writes them are read as plain text, so a pile of `@A(` or `{`
-- cannot overflow the stack.
---@param st java-tools.java.scanner.State
---@return java-tools.java.Value
parse_value = function(st)
  if st.nesting < MAX_NESTING and (is(st, '@') or is(st, '{')) then
    st.nesting = st.nesting + 1
    local value = parse_group(st)
    st.nesting = st.nesting - 1

    return value
  end

  local toks, n, p = st.toks, st.n, st.p
  local strings = {}
  local parts = {}
  local dynamic = false
  local depth = 0
  local prev

  while p <= n do
    local t = toks[p]

    -- Two values in a row with no operator between: the annotation was never closed.
    if depth == 0 and prev and prev.t ~= 'op' and t.t ~= 'op' and not (prev.t == 'ident' and prev.v == 'new') then
      break
    end

    prev = t

    if t.t == 'op' then
      if t.v == '(' or t.v == '[' or t.v == '{' then
        depth = depth + 1
      elseif t.v == ')' or t.v == ']' or t.v == '}' then
        if depth == 0 then
          break
        end

        depth = depth - 1
      elseif t.v == ',' and depth == 0 then
        break
      elseif t.v == ';' then
        break
      end
    end

    if t.t == 'string' or t.t == 'text' then
      strings[#strings + 1] = t
    elseif not (t.t == 'op' and t.v == '+') then
      dynamic = true
    end

    parts[#parts + 1] = t.v
    p = p + 1
  end

  st.p = p

  if #strings > 0 then
    local vals = {}

    for i, s in ipairs(strings) do
      vals[i] = s.v
    end

    return { kind = 'string', value = table.concat(vals), strings = strings, dynamic = dynamic or nil }
  end

  return { kind = 'expr', value = table.concat(parts, '') }
end

---The annotation after an `@` that was just read.
---@param st java-tools.java.scanner.State
---@return java-tools.java.Annotation
parse_annotation = function(st)
  local toks, n = st.toks, st.n
  local start = toks[st.p - 1]
  local qualified = qualified_name(st)
  local row, col = rowcol(st, start)
  local ann = {
    qualified = qualified,
    name = qualified:match('([^.]+)$') or qualified,
    args = {},
    s = start.s,
    e = start.e,
    row = row,
    col = col,
  }

  if is(st, '(') then
    st.p = st.p + 1

    if not is(st, ')') then
      if toks[st.p] and toks[st.p].t == 'ident' and is(st, '=', 1) then
        -- `;` ends a broken annotation, so one missing `)` doesn't swallow the class.
        while st.p <= n and not is(st, ')') and not is(st, ';') do
          if toks[st.p].t == 'ident' and is(st, '=', 1) then
            local key = toks[st.p].v
            st.p = st.p + 2
            ann.args[key] = parse_value(st)

            if not is(st, ',') then
              break
            end
          else
            st.p = st.p + 1
          end
        end
      else
        ann.args.value = parse_value(st)
      end
    end

    if toks[st.p] then
      ann.e = toks[st.p].e
    end

    if is(st, ')') then
      st.p = st.p + 1
    end
  elseif toks[st.p - 1] then
    ann.e = toks[st.p - 1].e
  end

  return ann
end

M.annotation = parse_annotation

---Annotations and modifiers before a declaration.
---@param st java-tools.java.scanner.State
---@return java-tools.java.Annotation[] annotations
---@return table<string, boolean> modifiers
function M.prefix(st)
  local toks, n = st.toks, st.n
  local anns, mods = {}, {}

  while st.p <= n do
    local t = toks[st.p]

    if t.t == 'op' and t.v == '@' and not is(st, 'interface', 1) then
      st.p = st.p + 1
      anns[#anns + 1] = parse_annotation(st)
    elseif t.t == 'ident' and MODIFIERS[t.v] then
      mods[t.v] = true
      st.p = st.p + 1
    elseif t.t == 'ident' and t.v == 'non' and is(st, '-', 1) and is(st, 'sealed', 2) then
      mods['non-sealed'] = true
      st.p = st.p + 3
    else
      break
    end
  end

  return anns, mods
end

return M
