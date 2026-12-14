---@mod java-tools.tools.modern.rules.literals collection factories for literals
---
---@brief [[
---The collection factories of Java 9 replace the older wrappers when every element is a
---literal, which also proves none of them is null, the one thing the factories refuse:
---
---  `Collections.unmodifiableList(Arrays.asList("a", "b"))`  ->  `List.of("a", "b")`
---  `Collections.singletonList("a")`                         ->  `List.of("a")`
---  `Collections.singletonMap("a", 1)`                       ->  `Map.of("a", 1)`
---
---The import of `List` or `Map` is added when the file lacks it. A set is never offered,
---because `Set.of` rejects duplicates and iterates in an order that changes between runs.
---@brief ]]

local code = require('java-tools.tools.modern.code')
local facts = require('java-tools.tools.modern.facts')
local imports = require('java-tools.java.imports')

local M = {}

---Whether token `k` is a literal that cannot be null.
---@param f java-tools.concurrency.File
---@param k integer
---@return boolean
local function literal(f, k)
  local t = f.toks[k]

  return t.t == 'string' or t.t == 'number' or t.t == 'char' or t.t == 'ident' and (t.v == 'true' or t.v == 'false')
end

---The literal arguments of the call opened at token `open`, as text. Nil when there is
---none, or one is not a plain literal.
---@param f java-tools.concurrency.File
---@param open integer
---@param want? integer Number of arguments the call must have.
---@return string[]|nil
local function literal_args(f, open, want)
  local args, out = f:args(open), {}

  if #args == 0 or want and #args ~= want then
    return nil
  end

  for _, range in ipairs(args) do
    if range[1] ~= range[2] or not literal(f, range[1]) then
      return nil
    end

    out[#out + 1] = f:slice(range[1], range[2])
  end

  return out
end

---The edits that replace tokens `k` to `last` with `Factory.of(args)` and import it.
---@param f java-tools.concurrency.File
---@param k integer
---@param last integer
---@param owner string `List` or `Map`.
---@param args string[]
---@return table
local function factory(f, k, last, owner, args)
  local edits = { f:replace(k, last, ('%s.of(%s)'):format(owner, table.concat(args, ', '))) }

  for _, edit in ipairs(imports.edits(f.lines, { 'java.util.' .. owner })) do
    edits[#edits + 1] = { raw = edit }
  end

  return code.hint(f, k, last, 'collection-factory', owner .. '.of says this directly, and refuses null', {
    title = ('Use %s.of'):format(owner),
    edits = edits,
  })
end

---The call `Collections.<name>(...)` at token `k`, as the argument list and its last token.
---@param f java-tools.concurrency.File
---@param k integer
---@param name string
---@return integer|nil open, integer|nil close
local function collections_call(f, k, name)
  if f:seq(k, 'Collections', '.', name, '(') and not f:is(k - 1, '.') then
    return k + 3, f:pair(k + 3)
  end
end

---@param f java-tools.concurrency.File
---@param k integer
---@return table|nil
local function at(f, k)
  local open, close = collections_call(f, k, 'unmodifiableList')

  if open and f:seq(open + 1, 'Arrays', '.', 'asList', '(') and f:pair(open + 4) == close - 1 then
    local args = literal_args(f, open + 4)

    return args and factory(f, k, close, 'List', args)
  end

  open, close = collections_call(f, k, 'singletonList')

  local args = open and literal_args(f, open, 1)

  if args then
    return factory(f, k, close, 'List', args)
  end

  open, close = collections_call(f, k, 'singletonMap')
  args = open and literal_args(f, open, 2)

  return args and factory(f, k, close, 'Map', args)
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not facts.supported('collection_factories', f.major, f.preview) or not f.text:find('Collections', 1, true) then
    return out
  end

  for k, t in ipairs(f.toks) do
    if t.t == 'ident' and t.v == 'Collections' then
      out[#out + 1] = at(f, k) or nil
    end
  end

  return out
end

return M
