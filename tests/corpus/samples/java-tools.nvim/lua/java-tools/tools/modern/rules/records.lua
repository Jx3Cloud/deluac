---@mod java-tools.tools.modern.rules.records data classes as records
---
---@brief [[
---A class that only holds its fields becomes a record (Java 16, JEP 395). It has to be
---final, or Lombok's `@Value`, and extend nothing. Its instance fields are private and
---final with no initializer, and one constructor, as visible as the class, only assigns
---them. Accessors, `equals`, `hashCode` and `toString` that the record writes itself
---are removed, as long as each is the plain version: an accessor that returns its field,
---and the other three using every field. Other methods stay and keep working, because a
---record has the same private fields.
---
---Nothing is offered for a class that mutates a field, has an instance initializer or a
---nested type, or carries any annotation besides `@Value`, `@Deprecated` and
---`@SuppressWarnings`: that rules out JPA entities and embeddables, which cannot be
---records, and Spring beans. Fields may only carry validation and JSON annotations,
---which a record component keeps.
---
---The conversion is never part of the whole-file fix: Lombok getters become `x()`, and
---a record's `toString` has its own format.
---@brief ]]

local code = require('java-tools.tools.modern.code')
local facts = require('java-tools.tools.modern.facts')
local members = require('java-tools.tools.modern.members')
local header = require('java-tools.tools.modern.record_header')
local types = require('java-tools.tools.modern.types')

local M = {}

local CLASS_ANNOTATIONS = { Value = true, Deprecated = true, SuppressWarnings = true }

local FIELD_ANNOTATIONS = {
  NotNull = true,
  Nullable = true,
  NotBlank = true,
  NotEmpty = true,
  Size = true,
  Min = true,
  Max = true,
  Email = true,
  Pattern = true,
  Valid = true,
  JsonProperty = true,
  JsonIgnore = true,
}

-- Operators that make `x op= y` an assignment.
local ASSIGNMENT = {
  ['+'] = true,
  ['-'] = true,
  ['*'] = true,
  ['/'] = true,
  ['%'] = true,
  ['&'] = true,
  ['|'] = true,
  ['^'] = true,
}

---The access of a member: the one of its modifiers, or package.
---@param mods table<string, boolean>
---@return string
local function access(mods)
  return mods.public and 'public' or mods.protected and 'protected' or mods.private and 'private' or 'package'
end

---Whether the tokens from `a` to `b` write to one of `names`.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@param names table<string, boolean>
---@return boolean
local function assigns(f, a, b, names)
  for k = a, b do
    local name = f:name(k)

    if name and names[name] then
      local nxt = f.toks[k + 1]
      local plain = nxt and nxt.v == '=' or nxt and ASSIGNMENT[nxt.v] and f:is(k + 2, '=')
      local step = f:is(k + 1, '+') and f:is(k + 2, '+')
        or f:is(k + 1, '-') and f:is(k + 2, '-')
        or f:is(k - 1, '+') and f:is(k - 2, '+')
        or f:is(k - 1, '-') and f:is(k - 2, '-')

      if plain or step then
        return true
      end
    end
  end

  return false
end

---Whether every name of `names` appears in the tokens from `a` to `b`.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@param names string[]
---@return boolean
local function uses_all(f, a, b, names)
  local seen = {}

  for k = a, b do
    seen[f.toks[k].v] = true
  end

  for _, name in ipairs(names) do
    if not seen[name] then
      return false
    end
  end

  return true
end

---Whether the field member `m` can be a record component.
---@param m java-tools.modern.Member
---@param lombok boolean
---@return boolean
local function component_ok(m, lombok)
  if m.multi or m.init or m.mods.public or m.mods.protected or m.mods.transient or m.mods.volatile then
    return false
  end

  if not lombok and not (m.mods.private and m.mods.final) then
    return false
  end

  for _, a in ipairs(m.anns) do
    if not FIELD_ANNOTATIONS[a.name] then
      return false
    end
  end

  return true
end

---The fields in the order of the constructor's parameters, when the constructor only
---assigns them. Nil when it does more or does not match.
---@param f java-tools.concurrency.File
---@param ctor java-tools.modern.Member
---@param by_name table<string, java-tools.modern.Member>
---@param count integer
---@return java-tools.modern.Member[]|nil
local function canonical(f, ctor, by_name, count)
  local ordered, seen = {}, {}
  local stmts = ctor.body and code.statements(f, ctor.body)

  if #ctor.params ~= count or not stmts or #stmts ~= count then
    return nil
  end

  for _, p in ipairs(ctor.params) do
    local from = f:is(p[1], 'final') and p[1] + 1 or p[1]
    local field = by_name[f.toks[p[2]].v]

    if
      f:is(from, '@')
      or not field
      or seen[field.name]
      or from >= p[2]
      or types.squash(f:slice(from, p[2] - 1)) ~= types.squash(f:slice(field.type_a, field.type_b))
    then
      return nil
    end

    seen[field.name] = true
    ordered[#ordered + 1] = field
  end

  for _, s in ipairs(stmts) do
    local a = s[1]

    if
      not (
        f:is(a, 'this')
        and f:is(a + 1, '.')
        and f:is(a + 3, '=')
        and f:is(a + 5, ';')
        and s[2] == a + 5
        and f.toks[a + 2].v == f.toks[a + 4].v
        and by_name[f.toks[a + 2].v]
      )
    then
      return nil
    end
  end

  return ordered
end

---The names of the fields in `fields`.
---@param fields java-tools.modern.Member[]
---@return string[], table<string, boolean>
local function names_of(fields)
  local list, set = {}, {}

  for _, m in ipairs(fields) do
    list[#list + 1] = m.name
    set[m.name] = true
  end

  return list, set
end

---Members to remove and whether the class is fit to become a record.
---@param f java-tools.concurrency.File
---@param all java-tools.modern.Member[]
---@param lombok boolean
---@param class_mods table<string, boolean>
---@return { fields: java-tools.modern.Member[], remove: java-tools.modern.Member[] }|nil
local function plan(f, all, lombok, class_mods)
  local fields, by_name, ctors, rest = {}, {}, {}, {}

  for _, m in ipairs(all) do
    if m.kind == 'type' or m.kind == 'init' and not m.mods.static then
      return nil
    elseif m.kind == 'field' and not m.mods.static then
      if not component_ok(m, lombok) then
        return nil
      end

      fields[#fields + 1], by_name[m.name] = m, m
    elseif m.kind == 'ctor' then
      ctors[#ctors + 1] = m
    elseif m.kind == 'method' then
      rest[#rest + 1] = m
    end
  end

  local list, set = names_of(fields)
  local remove = vim.list_slice(fields)

  if #fields == 0 or #ctors ~= (lombok and 0 or 1) then
    return nil
  end

  if ctors[1] then
    local ordered = canonical(f, ctors[1], by_name, #fields)

    if not ordered or access(ctors[1].mods) ~= access(class_mods) then
      return nil
    end

    fields = ordered
    remove[#remove + 1] = ctors[1]
  end

  for _, m in ipairs(rest) do
    local arity = ({ equals = 1, hashCode = 0, toString = 0 })[m.name]
    local field = by_name[m.name]
    local body = m.body and m.body + 1

    if arity == #m.params and m.body and not m.mods.static then
      if not uses_all(f, m.body, m.b, list) then
        return nil
      end

      remove[#remove + 1] = m
    elseif field and #m.params == 0 and body then
      local plain = f:is(body, 'return')
        and (
          f:is(body + 1, field.name) and body + 2
          or f:is(body + 1, 'this') and f:is(body + 2, '.') and f:is(body + 3, field.name) and body + 4
        )

      if
        not (
          m.mods.public
          and plain
          and f:is(plain, ';')
          and m.b == plain + 1
          and types.squash(f:slice(m.type_a, m.type_b)) == types.squash(f:slice(field.type_a, field.type_b))
        )
      then
        return nil
      end

      remove[#remove + 1] = m
    elseif m.body and assigns(f, m.body, m.b, set) then
      return nil
    end
  end

  return { fields = fields, remove = remove }
end

---@param f java-tools.concurrency.File
---@param ty java-tools.java.Type
---@return table|nil
local function convert(f, ty)
  local lombok = header.is_lombok_value(f, ty)

  if
    ty.kind ~= 'class'
    or #ty.extends > 0
    or ty.modifiers.abstract
    or not (ty.modifiers.final or lombok)
    or ty.outer and not ty.modifiers.static
  then
    return nil
  end

  for _, a in ipairs(ty.annotations) do
    if not CLASS_ANNOTATIONS[a.name] or a.name == 'Value' and not lombok then
      return nil
    end
  end

  local first = code.tok_index(f, ty.s)
  local kw = first

  while f.toks[kw] and not f:is(kw, 'class') do
    kw = kw + 1
  end

  local tail = f:is(kw + 2, '<') and f:generic_end(kw + 2) or kw + 1
  local open = tail

  while f.toks[open] and not f:is(open, '{') do
    open = open + 1
  end

  local all = f.toks[open] and members.of(f, open, ty.name)
  local result = all and plan(f, all, lombok, ty.modifiers)

  if
    not result
    or lombok
      and header.calls_getter(
        f,
        vim.tbl_map(function(m)
          return m.name
        end, result.fields)
      )
  then
    return nil
  end

  local edits = header.header_edits(f, ty, { first = first, kw = kw, tail = tail }, result.fields, lombok)

  for _, m in ipairs(result.remove) do
    edits[#edits + 1] = code.delete(f, m.a, m.b)
  end

  local title = lombok and 'Convert to a record (callers use x() where they used getX())' or 'Convert to a record'

  return code.hint(f, kw + 1, kw + 1, 'record', ('%s only holds its fields and can be a record'):format(ty.name), {
    title = title,
    edits = edits,
    bulk = false,
  })
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not facts.supported('records', f.major, f.preview) then
    return out
  end

  for _, ty in ipairs(f:parsed().all_types) do
    out[#out + 1] = convert(f, ty) or nil
  end

  return out
end

return M
