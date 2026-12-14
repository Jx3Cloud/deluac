---@mod java-tools.java.scanner.parse.members Class member parser
---
---@brief [[
---Fields, methods, constructors, enum constants and parameters of a type body. Nested types
---go back to the declaration parser, which hands itself in.
---@brief ]]

local cursor = require('java-tools.java.scanner.parse.cursor')
local annotations = require('java-tools.java.scanner.parse.annotations')
local types = require('java-tools.java.scanner.parse.types')
local bodies = require('java-tools.java.scanner.parse.bodies')

local is, rowcol, skip_group = cursor.is, cursor.rowcol, cursor.skip_group
local prefix, parse_type, type_list, scan_body = annotations.prefix, types.parse_type, types.type_list, bodies.scan_body
local type_params = types.type_params

local M = {}

local TYPE_KW = { class = true, interface = true, enum = true, record = true }

M.TYPE_KW = TYPE_KW

---The parameters between parentheses, after the current `(`.
---@param st java-tools.java.scanner.State
---@return { name: string, type: string, annotations: java-tools.java.Annotation[] }[]
local function parse_params(st)
  local toks, n = st.toks, st.n
  local params = {}

  if not is(st, '(') then
    return params
  end

  st.p = st.p + 1

  while st.p <= n and not is(st, ')') do
    local anns = prefix(st)
    local t = parse_type(st)

    if t and toks[st.p] and toks[st.p].t == 'ident' then
      params[#params + 1] = { name = toks[st.p].v, type = t, annotations = anns }
      st.p = st.p + 1

      while is(st, '[') and is(st, ']', 1) do
        st.p = st.p + 2
      end
    end

    -- Skip to the next parameter.
    local p = st.p
    local depth = 0

    while p <= n do
      local tk = toks[p]

      if tk.t == 'op' then
        if tk.v == '(' or tk.v == '<' then
          depth = depth + 1
        elseif tk.v == ')' and depth == 0 then
          break
        elseif tk.v == ')' or tk.v == '>' then
          depth = depth - 1
        elseif tk.v == ',' and depth == 0 then
          p = p + 1
          break
        end
      end

      p = p + 1
    end

    st.p = p
  end

  st.p = st.p + 1

  return params
end

M.parse_params = parse_params

---Enum constants, up to the `;` or the closing brace that ends them.
---@param st java-tools.java.scanner.State
---@param decl java-tools.java.Type
local function parse_constants(st, decl)
  local toks, n = st.toks, st.n

  while st.p <= n and not is(st, ';') and not is(st, '}') do
    prefix(st)
    local t = toks[st.p]

    if t and t.t == 'ident' then
      decl.constants[#decl.constants + 1] = t.v
      st.p = st.p + 1
    end

    if is(st, '(') then
      skip_group(st, '(', ')')
    end

    if is(st, '{') then
      skip_group(st, '{', '}')
    end

    if is(st, ',') then
      st.p = st.p + 1
    elseif not is(st, ';') and not is(st, '}') then
      st.p = st.p + 1
    end
  end

  if is(st, ';') then
    st.p = st.p + 1
  end
end

---Reads up to the end of a method or constructor: the body, or the `;` of an abstract one.
---@param st java-tools.java.scanner.State
---@param decl java-tools.java.Type
---@param m java-tools.java.Method
local function finish_method(st, decl, m)
  if is(st, '{') then
    scan_body(st, m)
  elseif is(st, ';') then
    st.p = st.p + 1
  end

  decl.methods[#decl.methods + 1] = m
end

---A constructor, whose name `tk` is the current token.
---@param st java-tools.java.scanner.State
---@param decl java-tools.java.Type
---@param anns java-tools.java.Annotation[]
---@param mods table<string, boolean>
---@param tk java-tools.java.Token
---@param generics? string[] Type parameters declared before the name.
local function parse_constructor(st, decl, anns, mods, tk, generics)
  local row, col = rowcol(st, tk)
  st.p = st.p + 1
  local m = {
    name = tk.v,
    constructor = true,
    params = parse_params(st),
    annotations = anns,
    modifiers = mods,
    row = row,
    col = col,
    s = tk.s,
    generics = generics,
    returns = {},
    model = {},
    throws = {},
  }

  while st.p <= st.n and not is(st, '{') and not is(st, ';') and not is(st, '}') do
    if is(st, 'throws') then
      st.p = st.p + 1
      m.throws = type_list(st)
    else
      st.p = st.p + 1
    end
  end

  finish_method(st, decl, m)
end

---A method, whose type is `ty` and whose name `name` is the current token.
---@param st java-tools.java.scanner.State
---@param decl java-tools.java.Type
---@param anns java-tools.java.Annotation[]
---@param mods table<string, boolean>
---@param ty string
---@param name java-tools.java.Token
---@param generics? string[] Type parameters declared before the type.
local function parse_method(st, decl, anns, mods, ty, name, generics)
  local row, col = rowcol(st, name)
  st.p = st.p + 1
  local m = {
    name = name.v,
    type = ty,
    constructor = false,
    params = parse_params(st),
    annotations = anns,
    modifiers = mods,
    row = row,
    col = col,
    s = name.s,
    generics = generics,
    returns = {},
    model = {},
    throws = {},
  }

  while st.p <= st.n and not is(st, '{') and not is(st, ';') and not is(st, '}') do
    if is(st, '(') then
      skip_group(st, '(', ')')
    elseif is(st, 'throws') then
      st.p = st.p + 1
      m.throws = type_list(st)
    else
      st.p = st.p + 1
    end
  end

  finish_method(st, decl, m)
end

---Skips what a field is set to, up to the `,` or `;` after it.
---@param st java-tools.java.scanner.State
local function skip_initializer(st)
  local toks, n, p = st.toks, st.n, st.p + 1
  local depth = 0

  while p <= n do
    local x = toks[p]

    if x.t == 'op' then
      if x.v == '(' or x.v == '{' or x.v == '[' then
        depth = depth + 1
      elseif x.v == ')' or x.v == '}' or x.v == ']' then
        if depth == 0 then
          break
        end

        depth = depth - 1
      elseif (x.v == ',' or x.v == ';') and depth == 0 then
        break
      end
    end

    p = p + 1
  end

  st.p = p
end

---Fields of type `ty`, possibly several in one declaration.
---@param st java-tools.java.scanner.State
---@param decl java-tools.java.Type
---@param anns java-tools.java.Annotation[]
---@param mods table<string, boolean>
---@param ty string
local function parse_fields(st, decl, anns, mods, ty)
  while true do
    local nm = st.toks[st.p]

    if not (nm and nm.t == 'ident') then
      break
    end

    local r, c = rowcol(st, nm)
    local field = {
      name = nm.v,
      type = ty,
      annotations = anns,
      modifiers = mods,
      row = r,
      col = c,
      s = nm.s,
    }
    decl.fields[#decl.fields + 1] = field
    st.p = st.p + 1

    while is(st, '[') and is(st, ']', 1) do
      st.p = st.p + 2
    end

    if is(st, '=') then
      field.initialized = true
      skip_initializer(st)
    end

    if is(st, ',') then
      st.p = st.p + 1
    else
      break
    end
  end

  if is(st, ';') then
    st.p = st.p + 1
  end
end

---A member that is not a nested type: a constructor, a method or fields.
---@param st java-tools.java.scanner.State
---@param decl java-tools.java.Type
---@param anns java-tools.java.Annotation[]
---@param mods table<string, boolean>
local function parse_member(st, decl, anns, mods)
  local generics

  if is(st, '<') then
    local from = st.p
    skip_group(st, '<', '>')
    generics = type_params(st, from, st.p)
  end

  local tk = st.toks[st.p]

  if tk and tk.t == 'ident' and tk.v == decl.name and is(st, '(', 1) then
    return parse_constructor(st, decl, anns, mods, tk, generics)
  end

  local ty = parse_type(st)
  local name = st.toks[st.p]

  if ty and name and name.t == 'ident' then
    if is(st, '(', 1) then
      parse_method(st, decl, anns, mods, ty, name, generics)
    else
      parse_fields(st, decl, anns, mods, ty)
    end
  end
end

---Members of a type body. The current token is the first token after `{`.
---@param st java-tools.java.scanner.State
---@param decl java-tools.java.Type
---@param parse_type_decl function Reads a nested type: `(st, annotations, modifiers, outer)`, gives the type or nil.
function M.parse_body(st, decl, parse_type_decl)
  local toks, n = st.toks, st.n

  if decl.kind == 'enum' then
    parse_constants(st, decl)
  end

  while st.p <= n and not is(st, '}') do
    local start = st.p
    local anns, mods = prefix(st)
    local t = toks[st.p]

    if not t then
      break
    end

    if t.t == 'op' and t.v == ';' then
      st.p = st.p + 1
    elseif t.t == 'op' and t.v == '{' then
      skip_group(st, '{', '}')
    elseif
      (t.t == 'ident' and TYPE_KW[t.v] and toks[st.p + 1] and toks[st.p + 1].t == 'ident')
      or (t.t == 'op' and t.v == '@' and is(st, 'interface', 1))
    then
      local inner = parse_type_decl(st, anns, mods, decl)

      if inner then
        decl.types[#decl.types + 1] = inner
      end
    else
      parse_member(st, decl, anns, mods)
    end

    -- Never stall on code we don't understand.
    if st.p == start then
      st.p = st.p + 1
    end
  end

  if is(st, '}') then
    st.p = st.p + 1
  end
end

return M
