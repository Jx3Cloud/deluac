---@mod java-tools.java.scanner.parse Java declaration parser
---
---@brief [[
---Turns tokens into the package, imports and types of a file. One `scan` call makes a state
---object with the tokens and the position in them, and the modules next to this one read
---their part of the file with it: annotations, types, members, method bodies and
---type declarations.
---@brief ]]

local tokens = require('java-tools.java.scanner.tokens')
local cursor = require('java-tools.java.scanner.parse.cursor')
local annotations = require('java-tools.java.scanner.parse.annotations')
local members = require('java-tools.java.scanner.parse.members')
local decl = require('java-tools.java.scanner.parse.decl')

local tokenize, line_starts = tokens.tokenize, tokens.line_starts
local is, qualified_name = cursor.is, cursor.qualified_name
local prefix, parse_type_decl, TYPE_KW = annotations.prefix, decl.parse_type_decl, members.TYPE_KW

local M = {}

---@class java-tools.java.Value
---@field kind 'string'|'expr'|'array'|'annotation'
---@field value any string for string and expr, list for array, Annotation for annotation
---@field strings? java-tools.java.Token[] String tokens that make up a string value.
---@field dynamic? boolean The string mixes in non-literal parts.

---@class java-tools.java.Annotation
---@field name string Simple name, like `Query`.
---@field qualified string As written, like `jakarta.persistence.Entity` or `Entity`.
---@field args table<string, java-tools.java.Value>
---@field s integer
---@field e integer
---@field row integer
---@field col integer

---@class java-tools.java.Field
---@field name string
---@field type string
---@field annotations java-tools.java.Annotation[]
---@field modifiers table<string, boolean>
---@field initialized? boolean The field is set where it is declared.
---@field row integer
---@field col integer
---@field s integer

---@class java-tools.java.Method
---@field name string
---@field type string|nil Return type. Nil for constructors.
---@field params { name: string, type: string, annotations: java-tools.java.Annotation[] }[]
---@field annotations java-tools.java.Annotation[]
---@field modifiers table<string, boolean>
---@field constructor boolean
---@field generics? string[] Names of the type parameters declared before the type or name.
---@field row integer
---@field col integer
---@field s integer
---@field body_s? integer
---@field body_e? integer
---@field throws string[] Exceptions in the `throws` clause.
---@field returns string[] String literals returned, like view names.
---@field model string[] Names given to addAttribute, addObject or put on a model.
---@field unnamed_model? string[] Expressions given to addAttribute or addObject without a name.

---@class java-tools.java.Type
---@field kind 'class'|'interface'|'enum'|'record'|'annotation'
---@field name string
---@field qualified string package.Outer.Name
---@field annotations java-tools.java.Annotation[]
---@field modifiers table<string, boolean>
---@field extends string[]
---@field implements string[]
---@field generics? string[] Names of the type parameters, as in `<T, ID>`.
---@field fields java-tools.java.Field[]
---@field methods java-tools.java.Method[]
---@field components java-tools.java.Field[] Record components.
---@field constants string[] Enum constants.
---@field types java-tools.java.Type[] Nested types.
---@field outer? string
---@field row integer
---@field col integer
---@field s integer
---@field e integer

---@class java-tools.java.File
---@field package string|nil
---@field imports string[]
---@field static_imports string[]
---@field types java-tools.java.Type[] Top-level types.
---@field all_types java-tools.java.Type[] Every type, nested ones too.

---Reads `package` and `import` lines into the result.
---@param st java-tools.java.scanner.State
---@param t java-tools.java.Token The current token, `package` or `import`.
local function parse_header(st, t)
  st.p = st.p + 1

  if t.v == 'package' then
    st.result.package = qualified_name(st)

    return
  end

  local static = false

  if is(st, 'static') then
    static = true
    st.p = st.p + 1
  end

  local name = qualified_name(st)

  if is(st, '.') and is(st, '*', 1) then
    name = name .. '.*'
    st.p = st.p + 2
  end

  table.insert(static and st.result.static_imports or st.result.imports, name)
end

---Parses Java source. Tokens and line starts that were already made for `text` can be
---handed in to save making them again.
---@param text string
---@param made_tokens? java-tools.java.Token[]
---@param line_offsets? integer[]
---@return java-tools.java.File
function M.scan(text, made_tokens, line_offsets)
  local st = cursor.new(made_tokens or tokenize(text), line_offsets or line_starts(text))
  local toks, n, result = st.toks, st.n, st.result

  while st.p <= n do
    local start = st.p
    local t = toks[start]

    if t.t == 'ident' and (t.v == 'package' or t.v == 'import') then
      parse_header(st, t)
    else
      local anns, mods = prefix(st)
      local k = toks[st.p]

      if k and ((k.t == 'ident' and TYPE_KW[k.v]) or (k.v == '@' and is(st, 'interface', 1))) then
        local type_decl = parse_type_decl(st, anns, mods, nil)

        if type_decl then
          result.types[#result.types + 1] = type_decl
        end
      elseif st.p == start then
        st.p = st.p + 1
      end
    end

    if st.p == start then
      st.p = st.p + 1
    end
  end

  return result
end

return M
