---@mod java-tools.tools.modern.record_header the edits that turn a class header into a record header
---
---@brief [[
---The header part of the class to record conversion: `class` becomes `record`, `final` goes,
---the components are written after the name, and Lombok's `@Value` and its import go.
---Which members to remove is decided by |java-tools.tools.modern.rules.records|.
---@brief ]]

local code = require('java-tools.tools.modern.code')

local M = {}

---Whether the class is Lombok's `@Value`.
---@param f java-tools.concurrency.File
---@param ty java-tools.java.Type
---@return boolean
function M.is_lombok_value(f, ty)
  local imports = f:parsed().imports

  return (vim.list_contains(imports, 'lombok.Value') or vim.list_contains(imports, 'lombok.*'))
    and require('java-tools.java.scanner').find(ty.annotations, 'Value') ~= nil
end

---Whether the file calls a getter Lombok made for one of the fields.
---@param f java-tools.concurrency.File
---@param names string[]
---@return boolean
function M.calls_getter(f, names)
  local wanted = {}

  for _, name in ipairs(names) do
    local cap = name:sub(1, 1):upper() .. name:sub(2)
    wanted['get' .. cap], wanted['is' .. cap] = true, true
  end

  for k, t in ipairs(f.toks) do
    if t.t == 'ident' and wanted[t.v] and f:is(k + 1, '(') then
      return true
    end
  end

  return false
end

---The text of the record's component list.
---@param f java-tools.concurrency.File
---@param fields java-tools.modern.Member[]
---@param base string
---@return string
local function components(f, fields, base)
  local parts = {}

  for _, m in ipairs(fields) do
    local text = {}

    for _, a in ipairs(m.anns) do
      text[#text + 1] = f:slice(a.a, a.b)
    end

    text[#text + 1] = f:slice(m.type_a, m.type_b) .. ' ' .. m.name
    parts[#parts + 1] = table.concat(text, ' ')
  end

  local line = table.concat(parts, ', ')

  if #line + #base < 100 then
    return '(' .. line .. ')'
  end

  local indent = '\n' .. base .. code.unit(base)

  return '(' .. indent .. table.concat(parts, ',' .. indent) .. ')'
end

---Edits for the header: no `final`, `record` for `class`, the components, and Lombok's
---annotation and import gone.
---@param f java-tools.concurrency.File
---@param ty java-tools.java.Type
---@param at { first: integer, kw: integer, tail: integer }
---@param fields java-tools.modern.Member[]
---@param lombok boolean
---@return table[]
function M.header_edits(f, ty, at, fields, lombok)
  local edits = { f:replace(at.kw, at.kw, 'record') }
  local base = code.indent(f, f.toks[at.first].s)
  local tail = f.toks[at.tail].e + 1

  edits[#edits + 1] = { s = tail, e = tail, text = components(f, fields, base) }

  for k = at.first, at.kw - 1 do
    if f:is(k, 'final') then
      edits[#edits + 1] = { s = f.toks[k].s, e = f.toks[k + 1].s, text = '' }
    end
  end

  if lombok then
    local value = require('java-tools.java.scanner').find(ty.annotations, 'Value')
    local a = code.tok_index(f, value.s)
    edits[#edits + 1] = code.delete(f, a, a + 1)

    local uses, import = 0, nil

    for k, t in ipairs(f.toks) do
      if t.t == 'ident' and t.v == 'Value' and f:is(k - 1, '@') then
        uses = uses + 1
      elseif f:is(k, 'import') and f:is(k + 1, 'lombok') and f:is(k + 3, 'Value') and f:is(k + 4, ';') then
        import = k
      end
    end

    if uses == 1 and import then
      edits[#edits + 1] = code.delete(f, import, import + 4)
    end
  end

  return edits
end

return M
