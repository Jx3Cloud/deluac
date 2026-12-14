---@mod java-tools.tools.modern.members the members of a class body, from its tokens
---
---@brief [[
---The scanner skips method bodies and does not say where a member ends, and a rewrite
---that removes members needs exactly that. This walks the tokens of one class body and
---gives each member its token range, modifiers, annotations and, for methods and
---fields, its type and name.
---@brief ]]

local M = {}

local MODIFIERS = {
  public = true,
  private = true,
  protected = true,
  static = true,
  final = true,
  abstract = true,
  synchronized = true,
  native = true,
  transient = true,
  volatile = true,
  default = true,
  strictfp = true,
}

---@class java-tools.modern.Member
---@field kind 'field'|'method'|'ctor'|'init'|'type'
---@field a integer First token, annotations included.
---@field b integer Last token.
---@field name? string
---@field mods table<string, boolean>
---@field anns { name: string, a: integer, b: integer }[]
---@field type_a? integer First token of the type of a field or the result of a method.
---@field type_b? integer
---@field params? { [1]: integer, [2]: integer }[] Token ranges of the parameters.
---@field body? integer Token of the `{` of a method or constructor body.
---@field multi? boolean A field declaration with several names.
---@field init? boolean A field with an initializer.

---Reads annotations and modifiers from token `k`. Gives the first token after them.
---@param f java-tools.concurrency.File
---@param k integer
---@return integer, table<string, boolean>, table[]
local function head(f, k)
  local mods, anns = {}, {}

  while true do
    if f:is(k, '@') and f:name(k + 1) and not f:is(k + 1, 'interface') then
      local e = k + 1

      while f:is(e + 1, '.') and f:name(e + 2) do
        e = e + 2
      end

      local name = f.toks[e].v

      if f:is(e + 1, '(') then
        e = f:pair(e + 1) or e
      end

      anns[#anns + 1] = { name = name, a = k, b = e }
      k = e + 1
    elseif f.toks[k] and f.toks[k].t == 'ident' and MODIFIERS[f.toks[k].v] then
      mods[f.toks[k].v] = true
      k = k + 1
    else
      return k, mods, anns
    end
  end
end

---Index of the first token from `k` that is one of `stops` outside any group.
---@param f java-tools.concurrency.File
---@param k integer
---@param stops table<string, boolean>
---@return integer|nil
local function find_stop(f, k, stops)
  while f.toks[k] do
    local t = f.toks[k]

    if t.t == 'op' and stops[t.v] then
      return k
    elseif t.t == 'op' and (t.v == '(' or t.v == '[' or t.v == '{') then
      k = f:pair(k)

      if not k then
        return nil
      end
    elseif t.t == 'op' and t.v == '<' and f:generic_end(k) then
      k = f:generic_end(k)
    end

    k = k + 1
  end
end

local DECLARATION = { class = true, interface = true, enum = true }

---Whether the member after its modifiers starts a nested type, at token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@return boolean
local function is_type(f, k)
  local t = f.toks[k]

  local record = t.v == 'record' and f:name(k + 1) and (f:is(k + 2, '(') or f:is(k + 2, '<'))

  return t.t == 'ident' and (DECLARATION[t.v] or record) or f:is(k, '@') and f:is(k + 1, 'interface')
end

---Reads the field or method that starts at token `k`, after its modifiers.
---@param f java-tools.concurrency.File
---@param m java-tools.modern.Member
---@param k integer
---@param class_name string
---@return boolean
local function read_declaration(f, m, k, class_name)
  if f:is(k, '<') and f:generic_end(k) then
    k = f:generic_end(k) + 1
  end

  local stop = find_stop(f, k, { ['('] = true, ['='] = true, [';'] = true })

  if not stop then
    return false
  end

  if f:is(stop, '(') then
    local close = f:pair(stop)
    local after = close and find_stop(f, close + 1, { ['{'] = true, [';'] = true })

    if not after then
      return false
    end

    m.name, m.params = f:name(stop - 1), f:args(stop)
    m.kind = m.name == class_name and stop - 1 == k and 'ctor' or 'method'
    m.type_a, m.type_b = k, stop - 2
    m.body = f:is(after, '{') and after or nil
    m.b = m.body and f:pair(after) or after

    return m.b ~= nil
  end

  m.kind, m.name, m.type_a, m.type_b = 'field', f:name(stop - 1), k, stop - 2
  m.init = f:is(stop, '=')

  local last = find_stop(f, stop, { [';'] = true })
  m.multi = find_stop(f, stop, { [','] = true, [';'] = true }) ~= last
  m.b = last

  return last ~= nil
end

---The members of the class whose body opens at token `open`.
---@param f java-tools.concurrency.File
---@param open integer
---@param class_name string
---@return java-tools.modern.Member[]|nil
function M.of(f, open, class_name)
  local close = f:pair(open)
  local out, k = {}, open + 1

  while close and k < close do
    local after, mods, anns = head(f, k)
    local m = { a = k, mods = mods, anns = anns, kind = 'type' }

    if f:is(after, '{') then
      m.kind, m.b = 'init', f:pair(after)
    elseif is_type(f, after) then
      local brace = find_stop(f, after, { ['{'] = true })
      m.b = brace and f:pair(brace)
    elseif f:is(after, ';') then
      m.kind, m.b = 'init', after
    elseif not read_declaration(f, m, after, class_name) then
      return nil
    end

    if not m.b or m.b > close then
      return nil
    end

    out[#out + 1] = m
    k = m.b + 1
  end

  return out
end

return M
