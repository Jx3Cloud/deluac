---@mod java-tools.tools.modern.rules.sealed sealed hierarchies
---
---@brief [[
---An interface or abstract class becomes `sealed ... permits A, B` (Java 17, JEP 409) when
---every type that extends or implements it is in this file and a switch in the file has a
---case for each of them, which means the compiler could check that switch for
---completeness. The project index has to be built to be sure there is no implementation
---in another file.
---
---A permitted class that is neither final, a record nor an enum gets `non-sealed`, so its
---own subclasses keep working. An interface with one abstract method is left alone, since
---a lambda elsewhere may implement it, and so is a hierarchy with an anonymous
---implementation in this file.
---
---It is a hint, and not part of the whole-file fix.
---@brief ]]

local code = require('java-tools.tools.modern.code')
local facts = require('java-tools.tools.modern.facts')
local scanner = require('java-tools.java.scanner')
local types = require('java-tools.tools.modern.types')

local M = {}

---Whether the type is a candidate: an interface that is not functional, or an abstract class.
---@param ty java-tools.java.Type
---@return boolean
local function candidate(ty)
  if ty.kind == 'class' then
    return ty.modifiers.abstract == true
  elseif ty.kind ~= 'interface' then
    return false
  end

  local abstract = 0

  for _, m in ipairs(ty.methods) do
    if not m.body_s and not m.modifiers.default and not m.modifiers.static then
      abstract = abstract + 1
    end
  end

  return abstract ~= 1 and not scanner.find(ty.annotations, 'FunctionalInterface')
end

---Whether `ty` lists `name` among its supertypes.
---@param ty java-tools.java.Type
---@param name string
---@return boolean
local function extends(ty, name)
  for _, list in ipairs { ty.extends, ty.implements } do
    for _, super in ipairs(list) do
      if scanner.simple(super) == name then
        return true
      end
    end
  end

  return false
end

---The types of the file that extend `name`, or nil when the project has one elsewhere or
---the index is not ready.
---@param f java-tools.concurrency.File
---@param name string
---@return java-tools.java.Type[]|nil
local function implementations(f, name)
  local model = types.model(f)

  if not model then
    return nil
  end

  for _, entries in pairs(model.types) do
    for _, entry in ipairs(entries) do
      if entry.path ~= f.path and extends(entry.type, name) then
        return nil
      end
    end
  end

  local out = {}

  for _, ty in ipairs(f:parsed().all_types) do
    if extends(ty, name) then
      out[#out + 1] = ty
    end
  end

  return out
end

---Simple names that a `case` of any switch in the file tests.
---@param f java-tools.concurrency.File
---@return table<string, boolean>
local function cased(f)
  local seen = {}

  for k, t in ipairs(f.toks) do
    if t.t == 'ident' and t.v == 'case' and f:name(k + 1) and (f:name(k + 2) or f:is(k + 2, '(')) then
      seen[f.toks[k + 1].v] = true
    end
  end

  return seen
end

---Whether the file creates an anonymous subclass of `name`.
---@param f java-tools.concurrency.File
---@param name string
---@return boolean
local function anonymous(f, name)
  for k = 1, #f.toks do
    if f:is(k, 'new') and f:is(k + 1, name) and f:is(k + 2, '(') and f:is((f:pair(k + 2) or k) + 1, '{') then
      return true
    end
  end

  return false
end

---Token of the `class` or `interface` keyword of a type.
---@param f java-tools.concurrency.File
---@param ty java-tools.java.Type
---@return integer
local function keyword(f, ty)
  local k = code.tok_index(f, ty.s)

  while f.toks[k] and not (f:is(k, 'class') or f:is(k, 'interface')) do
    k = k + 1
  end

  return k
end

---Whether a type already says `sealed` or `non-sealed` in its header.
---@param f java-tools.concurrency.File
---@param ty java-tools.java.Type
---@return boolean
local function marked(f, ty)
  for k = code.tok_index(f, ty.s), keyword(f, ty) do
    if f:is(k, 'sealed') then
      return true
    end
  end

  return false
end

---@param f java-tools.concurrency.File
---@param ty java-tools.java.Type
---@return table|nil
local function seal(f, ty)
  if not candidate(ty) or marked(f, ty) or ty.modifiers.final or anonymous(f, ty.name) then
    return nil
  end

  local subs = implementations(f, ty.name)
  local seen = subs and #subs > 1 and cased(f)

  if not seen then
    return nil
  end

  local package = f:parsed().package
  local permits = {}

  for _, sub in ipairs(subs) do
    if not seen[sub.name] then
      return nil
    end

    permits[#permits + 1] = package and sub.qualified:sub(#package + 2) or sub.qualified
  end

  local kw = keyword(f, ty)
  local open = kw

  while f.toks[open] and not f:is(open, '{') do
    open = open + 1
  end

  local at = f.toks[open - 1].e + 1
  local edits = {
    { s = f.toks[kw].s, e = f.toks[kw].s, text = 'sealed ' },
    { s = at, e = at, text = ' permits ' .. table.concat(permits, ', ') },
  }

  for _, sub in ipairs(subs) do
    local open_kind = sub.kind == 'class' and not sub.modifiers.final or sub.kind == 'interface'

    if open_kind and not marked(f, sub) then
      local pos = f.toks[keyword(f, sub)].s
      edits[#edits + 1] = { s = pos, e = pos, text = 'non-sealed ' }
    end
  end

  local name = code.tok_index(f, ty.s)

  while f.toks[name] and f.toks[name].v ~= ty.name do
    name = name + 1
  end

  local message = ('Every implementation of %s is in this file, it can be sealed'):format(ty.name)

  return code.hint(f, name, name, 'sealed', message, { title = 'Make it sealed', edits = edits, bulk = false })
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not facts.supported('sealed', f.major, f.preview) or not f.text:find('case', 1, true) then
    return out
  end

  for _, ty in ipairs(f:parsed().all_types) do
    out[#out + 1] = seal(f, ty) or nil
  end

  return out
end

return M
