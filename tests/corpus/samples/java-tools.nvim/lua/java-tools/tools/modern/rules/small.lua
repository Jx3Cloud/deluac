---@mod java-tools.tools.modern.rules.small small library replacements
---
---@brief [[
---Method calls that newer releases do shorter:
---
---  `s.trim().isEmpty()`, `s.strip().isEmpty()` and `s.trim().length() == 0` become
---  `s.isBlank()` (Java 11) for a name declared as a String. `isBlank` counts Unicode white
---  space, where `trim` only removes characters up to a space.
---  `!opt.isPresent()` becomes `opt.isEmpty()` (Java 11) for a name declared as an Optional.
---  `.collect(Collectors.toList())` becomes `.toList()` (Java 16) when the list is never
---  changed: it is read at once with `size`, `get`, `stream` and the like, or it is kept
---  in a local variable that is only read the same way. `toList()` returns an unmodifiable
---  list. Files that use Reactor are left alone, since `Flux.collect` has no `toList`.
---  `new Locale(language)`, `new Locale(language, country)` and the three argument form become
---  `Locale.of(...)` (Java 19, where the constructors are deprecated). A file that imports
---  another `Locale` than the one of `java.util` is left alone.
---@brief ]]

local code = require('java-tools.tools.modern.code')
local facts = require('java-tools.tools.modern.facts')

local M = {}

local READ_ONLY = {
  size = true,
  isEmpty = true,
  get = true,
  contains = true,
  stream = true,
  forEach = true,
  indexOf = true,
  lastIndexOf = true,
  iterator = true,
  containsAll = true,
  parallelStream = true,
}

local OPTIONALS = { Optional = true, OptionalInt = true, OptionalLong = true, OptionalDouble = true }

local REACTIVE = { Flux = true, Mono = true, Observable = true, Flowable = true }

---`name.trim().isEmpty()` and its variants, at the `trim` or `strip` token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@return table|nil
local function blank(f, k)
  local name = f:name(k - 2)
  local call = f:is(k - 1, '.') and f:is(k + 1, '(') and f:is(k + 2, ')') and f:is(k + 3, '.')

  if not (call and name and not f:is(k - 3, '.') and f:type_before(name, k) == 'String') then
    return nil
  end

  local last = f:is(k + 4, 'isEmpty') and f:is(k + 5, '(') and f:is(k + 6, ')') and k + 6
    or f:is(k, 'trim')
      and f:is(k + 4, 'length')
      and f:is(k + 5, '(')
      and f:is(k + 6, ')')
      and f:is(k + 7, '==')
      and f.toks[k + 8]
      and f.toks[k + 8].v == '0'
      and k + 8

  if last then
    return code.hint(f, k, last, 'is-blank', 'String.isBlank() says this directly', {
      title = 'Use isBlank()',
      edits = { f:replace(k, last, 'isBlank()') },
    })
  end
end

---`!opt.isPresent()` at the `!` token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@return table|nil
local function empty(f, k)
  local name = f:name(k + 1)

  if
    name
    and not f:is(k - 1, '.')
    and f:is(k + 2, '.')
    and f:is(k + 3, 'isPresent')
    and f:is(k + 4, '(')
    and f:is(k + 5, ')')
    and OPTIONALS[f:type_before(name, k) or '']
  then
    return code.hint(f, k, k + 5, 'optional-is-empty', 'Optional.isEmpty() says this directly', {
      title = 'Use isEmpty()',
      edits = { f:replace(k, k + 5, name .. '.isEmpty()') },
    })
  end
end

---Whether every use of `name` in the method that holds token `k` only reads the list.
---@param f java-tools.concurrency.File
---@param k integer
---@param name string
---@param decl integer Token of the declared name.
---@return boolean
local function only_read(f, k, name, decl)
  local method = f:method_of(k)

  if not method then
    return false
  end

  for j = code.tok_index(f, method.body_s), code.tok_index(f, method.body_e) do
    local reads = f:is(j + 1, '.') and READ_ONLY[f:name(j + 2) or ''] and f:is(j + 3, '(')
      or f:is(j - 1, ':') and f:is(j + 1, ')')

    if j ~= decl and f:is(j, name) and not f:is(j - 1, '.') and not reads then
      return false
    end
  end

  return true
end

---The token of the name a statement declares around token `k`, when the statement is
---`[final] Type name = <stream>.collect(...);`.
---@param f java-tools.concurrency.File
---@param k integer
---@return integer|nil
local function declared(f, k)
  local s = k

  while
    s > 1
    and not (f.toks[s - 1].t == 'op' and (f.toks[s - 1].v == ';' or f.toks[s - 1].v == '{' or f.toks[s - 1].v == '}'))
  do
    s = s - 1
  end

  local ts = f:is(s, 'final') and s + 1 or s
  local te = code.type_end(f, ts)

  return te and f:name(te + 1) and f:is(te + 2, '=') and te + 1 or nil
end

---`.collect(Collectors.toList())` at the `collect` token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@return table|nil
local function to_list(f, k)
  if not (f:is(k - 1, '.') and f:seq(k + 1, '(', 'Collectors', '.', 'toList', '(', ')', ')')) then
    return nil
  end

  local last = k + 7
  local immediate = f:is(last + 1, '.') and READ_ONLY[f:name(last + 2) or ''] and f:is(last + 3, '(')
  local decl = not immediate and f:is(last + 1, ';') and declared(f, k)

  if immediate or decl and only_read(f, k, f.toks[decl].v, decl) then
    return code.hint(f, k, last, 'stream-to-list', 'Stream.toList() is enough when the list is not changed', {
      title = 'Use toList()',
      edits = { f:replace(k, last, 'toList()') },
    })
  end
end

---`new Locale(...)` with one to three arguments, at the `Locale` token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@return table|nil
local function locale(f, k)
  local close = f:is(k - 1, 'new') and f:is(k + 1, '(') and f:pair(k + 1)
  local count = close and #f:args(k + 1) or 0
  local imported = f.text:match('import%s+([%w_.]+)%.Locale%s*;')

  if count >= 1 and count <= 3 and (not imported or imported == 'java.util') then
    return code.hint(f, k - 1, close, 'locale-of', 'Locale.of() replaces the deprecated constructor', {
      title = 'Use Locale.of()',
      edits = { f:replace(k - 1, k + 1, 'Locale.of(') },
    })
  end
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}
  local blanks = facts.supported('is_blank', f.major, f.preview)
  local optionals = facts.supported('optional_is_empty', f.major, f.preview)
  local lists = facts.supported('stream_to_list', f.major, f.preview)
  local locales = facts.supported('locale_of', f.major, f.preview)

  for name in pairs(REACTIVE) do
    lists = lists and not f:names()[name]
  end

  for k, t in ipairs(f.toks) do
    local found

    if t.t == 'ident' and blanks and (t.v == 'trim' or t.v == 'strip') then
      found = blank(f, k)
    elseif t.t == 'op' and t.v == '!' and optionals then
      found = empty(f, k)
    elseif t.t == 'ident' and t.v == 'collect' and lists then
      found = to_list(f, k)
    elseif t.t == 'ident' and t.v == 'Locale' and locales then
      found = locale(f, k)
    end

    out[#out + 1] = found or nil
  end

  return out
end

return M
