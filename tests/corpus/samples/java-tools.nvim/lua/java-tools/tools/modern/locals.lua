---@mod java-tools.tools.modern.locals declared names and where they are used
---
---@brief [[
---What the java.time rules share: whether a simple name like `Date` means the JDK class in
---this file, whether the java.time names a fix adds are free, the declaration of a local or
---a private field, every use of a name, whether a lambda or an inner class captures it, and
---the import a rewrite leaves unused.
---
---A declaration is one statement, `[final] Type name = init;`. A local sits in a method, a
---field has no method around it and is `private`.
---@brief ]]

local code = require('java-tools.tools.modern.code')
local types = require('java-tools.tools.modern.types')

local M = {}

local START = { [';'] = true, ['{'] = true, ['}'] = true }

-- Packages that also have a class of the same simple name, to refuse a wildcard that could mean either.
local RIVALS = { Date = 'java.sql.*' }

---Whether the simple name `simple` means the JDK class `qualified` in this file: imported by
---name, or by its package when nothing else could be meant, and not declared here.
---@param f java-tools.concurrency.File
---@param qualified string
---@return boolean
function M.resolves(f, qualified)
  local simple, pkg = qualified:match('([%w_]+)$'), qualified:match('^(.*)%.[%w_]+$')
  local explicit, wild = false, false

  for _, imp in ipairs(f:parsed().imports) do
    if imp == qualified then
      explicit = true
    elseif imp:match('([%w_]+)$') == simple or imp == RIVALS[simple] then
      return false
    elseif imp == pkg .. '.*' then
      wild = true
    end
  end

  for _, ty in ipairs(f:parsed().all_types) do
    if ty.name == simple then
      return false
    end
  end

  local model = types.model(f)

  return explicit or wild and not (model and model.types[simple])
end

---Whether a fix can write the simple names of `qualified` classes: each is imported already or
---not used in the file at all, so the import a fix adds cannot change what a name means.
---@param f java-tools.concurrency.File
---@param qualified string[]
---@return boolean
function M.free(f, qualified)
  local have = f:parsed().imports

  for _, name in ipairs(qualified) do
    local simple, pkg = name:match('([%w_]+)$'), name:match('^(.*)%.[%w_]+$')
    local known = vim.list_contains(have, name) or vim.list_contains(have, pkg .. '.*')

    if not known and f:names()[simple] then
      return false
    end
  end

  return true
end

---The declaration of a name at the type token `k`, or nil when the statement is not one.
---@param f java-tools.concurrency.File
---@param k integer Token of the type.
---@param field? boolean A private field instead of a local.
---@return table|nil
function M.decl(f, k, field)
  local first, mods = k, {}

  while f:name(first - 1) and (f.toks[first - 1].v == 'final' or field and f.toks[first - 1].v:find('^%l+$')) do
    first = first - 1
    mods[f.toks[first].v] = true
  end

  local before = f.toks[first - 1]
  local name = f:name(k + 1)
  local last = name and f:is(k + 2, '=') and code.stmt_last(f, k + 3)

  if not (before and before.t == 'op' and START[before.v] and last and f:is(last, ';')) then
    return nil
  end

  local method = f:method_of(k)

  if field then
    local plain = mods.private and not method
    local extra = vim.tbl_filter(function(m)
      return m ~= 'private' and m ~= 'static' and m ~= 'final'
    end, vim.tbl_keys(mods))

    if not plain or #extra > 0 then
      return nil
    end
  elseif not method or next(mods) and not mods.final then
    return nil
  end

  local open = not field and f:block_open(k)

  return {
    type = k,
    name = name,
    name_tok = k + 1,
    init_s = k + 3,
    last = last,
    method = method,
    scope_e = field and #f.toks or f:pair(open),
    field = field == true,
    static = mods.static == true,
  }
end

---The tokens after a declaration that are the name by itself, and whether the name also
---appears after a dot, which the scan cannot attribute to the declaration.
---@param f java-tools.concurrency.File
---@param d table
---@return integer[] plain, boolean dotted
function M.uses(f, d)
  local plain, dotted = {}, false

  for _, j in ipairs(f:positions(d.name)) do
    if j ~= d.name_tok and (d.field or j > d.last and j <= d.scope_e) then
      if f:is(j - 1, '.') then
        dotted = true
      else
        plain[#plain + 1] = j
      end
    end
  end

  return plain, dotted
end

---Last token of the lambda body that starts at token `k`, the one after `->`.
---@param f java-tools.concurrency.File
---@param k integer
---@return integer
local function lambda_end(f, k)
  if f:is(k, '{') then
    return f:pair(k) or k
  end

  local i = k

  while f.toks[i + 1] do
    local t = f.toks[i]

    if t.t == 'op' and (t.v == '(' or t.v == '[') and f:pair(i) then
      i = f:pair(i)
    elseif t.t == 'op' and (t.v == ',' or t.v == ';' or t.v == ')' or t.v == ']' or t.v == '}') then
      return i - 1
    end

    i = i + 1
  end

  return i
end

---Whether the `{` at token `k` opens an anonymous class body: a `new Type(...)` before it.
---@param f java-tools.concurrency.File
---@param k integer
---@return boolean
local function anonymous(f, k)
  local open = f:is(k - 1, ')') and f:pair(k - 1)
  local i = open and open - 1

  if i and f:is(i, '>') then
    while i > 1 and not f:is(i, '<') do
      i = i - 1
    end

    i = i - 1
  end

  while i and i > 2 and f:name(i) and f:is(i - 1, '.') do
    i = i - 2
  end

  return i ~= nil and f:name(i) ~= nil and f:is(i - 1, 'new')
end

---Whether a lambda, an anonymous class or a local class declared after the declaration holds
---one of the `uses` of the name, which would then be captured.
---@param f java-tools.concurrency.File
---@param d table
---@param uses integer[]
---@return boolean
function M.captured(f, d, uses)
  local function holds(a, b)
    for _, j in ipairs(uses) do
      if j >= a and j <= b then
        return true
      end
    end

    return false
  end

  for k = d.last + 1, d.scope_e do
    local t = f.toks[k]
    local a, b

    if t.t == 'op' and t.v == '->' then
      a, b = k + 1, lambda_end(f, k + 1)
    elseif t.t == 'op' and t.v == '{' and anonymous(f, k) then
      a, b = k, f:pair(k)
    elseif t.t == 'ident' and t.v == 'class' and not f:is(k - 1, '.') then
      a = k

      while f.toks[a] and not f:is(a, '{') and not f:is(a, ';') do
        a = a + 1
      end

      b = f:is(a, '{') and f:pair(a) or a
    end

    if a and holds(a, b or a) then
      return true
    end
  end

  return false
end

---The type a primitive or boxed number name was declared with before token `at`.
---@param f java-tools.concurrency.File
---@param name string
---@param at integer
---@return string|nil
function M.number_type(f, name, at)
  for k = at - 1, 2, -1 do
    local nxt = f.toks[k + 1]

    if
      f:name(k) == name
      and not f:is(k - 1, '.')
      and nxt
      and nxt.t == 'op'
      and (nxt.v == ';' or nxt.v == '=' or nxt.v == ',' or nxt.v == ')')
    then
      return f:name(k - 1)
    end
  end
end

---The edit that deletes the import of `qualified`, when the `covered` places that one fix
---rewrites are the only ones left that name it, comments and strings included. A file whose
---names go in several fixes keeps the import, since each fix has to stand alone.
---@param f java-tools.concurrency.File
---@param qualified string
---@param covered integer Names the fix rewrites.
---@return table|nil
function M.drop_import(f, qualified, covered)
  local simple, total = qualified:match('([%w_]+)$'), 0
  local parts = vim.split(qualified, '.', { plain = true })

  for _ in f.text:gmatch('%f[%w_]' .. simple .. '%f[^%w_]') do
    total = total + 1
  end

  if covered == 0 or total - 1 ~= covered then
    return nil
  end

  for _, k in ipairs(f:positions('import')) do
    local match = true

    for i, part in ipairs(parts) do
      match = match and f:is(k + 2 * i - 1, part) and f:is(k + 2 * i, i < #parts and '.' or ';')
    end

    if match then
      return code.delete(f, k, k + 2 * #parts)
    end
  end
end

return M
