---@mod java-tools.java.scanner.parse.decl Type declaration parser
---
---@brief [[
---Classes, interfaces, enums, records and annotation types: the header, then the body.
---@brief ]]

local cursor = require('java-tools.java.scanner.parse.cursor')
local types = require('java-tools.java.scanner.parse.types')
local members = require('java-tools.java.scanner.parse.members')

local is, rowcol, skip_group = cursor.is, cursor.rowcol, cursor.skip_group
local type_list, type_params = types.type_list, types.type_params
local parse_params, parse_body = members.parse_params, members.parse_body

local M = {}

---Reads the type that starts at the current `class`, `interface`, `enum`, `record` or `@interface`.
---@param st java-tools.java.scanner.State
---@param anns java-tools.java.Annotation[]
---@param mods table<string, boolean>
---@param outer java-tools.java.Type|nil
---@return java-tools.java.Type|nil
local function parse_type_decl(st, anns, mods, outer)
  local toks, n = st.toks, st.n
  local kw = toks[st.p]
  local kind = kw.v

  if kind == '@' then
    kind = 'annotation'
    st.p = st.p + 2
  else
    st.p = st.p + 1
  end

  local name_tok = toks[st.p]

  if not (name_tok and name_tok.t == 'ident') then
    return nil
  end

  st.p = st.p + 1

  local row, col = rowcol(st, name_tok)
  local prefix_q = outer and outer.qualified or st.result.package
  local decl = {
    kind = kind,
    name = name_tok.v,
    qualified = prefix_q and (prefix_q .. '.' .. name_tok.v) or name_tok.v,
    annotations = anns,
    modifiers = mods,
    extends = {},
    implements = {},
    fields = {},
    methods = {},
    components = {},
    constants = {},
    types = {},
    outer = outer and outer.qualified,
    row = row,
    col = col,
    s = (anns[1] and anns[1].s) or kw.s,
    e = name_tok.e,
  }

  if is(st, '<') then
    local from = st.p
    skip_group(st, '<', '>')
    decl.generics = type_params(st, from, st.p)
  end

  if kind == 'record' and is(st, '(') then
    for _, prm in ipairs(parse_params(st)) do
      decl.components[#decl.components + 1] = {
        name = prm.name,
        type = prm.type,
        annotations = prm.annotations,
        modifiers = {},
        row = row,
        col = col,
        s = name_tok.s,
      }
    end
  end

  while st.p <= n and not is(st, '{') and not is(st, ';') do
    local t = toks[st.p]

    if t.t == 'ident' and t.v == 'extends' then
      st.p = st.p + 1
      decl.extends = type_list(st)
    elseif t.t == 'ident' and t.v == 'implements' then
      st.p = st.p + 1
      decl.implements = type_list(st)
    elseif t.t == 'ident' and t.v == 'permits' then
      st.p = st.p + 1
      type_list(st)
    else
      st.p = st.p + 1
    end
  end

  local all = st.result.all_types
  all[#all + 1] = decl

  if is(st, '{') then
    st.p = st.p + 1
    parse_body(st, decl, parse_type_decl)
  end

  decl.e = toks[st.p - 1] and toks[st.p - 1].e or decl.e

  -- Record components are fields too, for tools that only look at fields.
  for _, c in ipairs(decl.components) do
    table.insert(decl.fields, 1, c)
  end

  return decl
end

M.parse_type_decl = parse_type_decl

return M
