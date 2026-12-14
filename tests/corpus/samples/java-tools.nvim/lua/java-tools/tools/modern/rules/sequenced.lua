---@mod java-tools.tools.modern.rules.sequenced first and last element of a list
---
---@brief [[
---Lists are sequenced collections from Java 21 (JEP 431), so the first and last element
---have a name:
---
---  `list.get(0)` becomes `list.getFirst()`.
---  `list.get(list.size() - 1)` becomes `list.getLast()`.
---  `list.remove(list.size() - 1)` becomes `list.removeLast()`.
---  `list.remove(0)` becomes `list.removeFirst()`, except for a `List<Integer>`, where
---  `remove(0)` is easy to read as removing the value.
---
---Only for a plain name declared as `List`, `ArrayList` or `LinkedList`, and on both sides
---of `size()` the same name. Sets and other collections are left alone. On an empty list
---the new methods throw `NoSuchElementException` where the old code threw
---`IndexOutOfBoundsException`, so the fix is left out of "Modernize this file".
---@brief ]]

local code = require('java-tools.tools.modern.code')
local facts = require('java-tools.tools.modern.facts')

local M = {}

local LISTS = { List = true, ArrayList = true, LinkedList = true }

local WHY = 'On an empty list it throws NoSuchElementException instead of IndexOutOfBoundsException.'

---Whether the list `name` is declared with `Integer` as its element type.
---@param f java-tools.concurrency.File
---@param name string
---@param k integer
---@return boolean
local function of_integers(f, name, k)
  local _, open = f:declaration(name, k, function(ty)
    return LISTS[ty] == true
  end)

  return open ~= nil and f:is(open + 1, 'Integer') and f:is(open + 2, '>')
end

---The last token of `name.<call>(...)` when the argument is `0` (`first`) or
---`name.size() - 1` (`last`), starting at the name at token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@param call string
---@return 'first'|'last'|nil which, integer|nil last
local function index_of(f, k, call)
  local name = f.toks[k].v

  if not (f:seq(k + 1, '.', call, '(') and f.toks[k + 4]) then
    return nil
  end

  local arg = f.toks[k + 4]

  if arg.t == 'number' and arg.v == '0' and f:is(k + 5, ')') then
    return 'first', k + 5
  end

  local size = f:seq(k + 4, name, '.', 'size', '(', ')', '-')
  local one = f.toks[k + 10]

  if size and one and one.t == 'number' and one.v == '1' and f:is(k + 11, ')') then
    return 'last', k + 11
  end
end

local ACTIONS = {
  get = { first = 'getFirst', last = 'getLast' },
  remove = { first = 'removeFirst', last = 'removeLast' },
}

---`name.get(0)` and its variants, at the name token `k`.
---@param f java-tools.concurrency.File
---@param k integer
---@return table|nil
local function sequenced(f, k)
  local name = f.toks[k].v
  local call = f:is(k + 2, 'get') and 'get' or f:is(k + 2, 'remove') and 'remove'
  local which, last = nil, nil

  if call and not f:is(k - 1, '.') then
    which, last = index_of(f, k, call)
  end

  if not (which and LISTS[f:type_before(name, k) or '']) then
    return nil
  end

  if call == 'remove' and which == 'first' and of_integers(f, name, k) then
    return nil
  end

  local method = ACTIONS[call][which]
  local fix = { title = 'Use ' .. method .. '()', edits = { f:replace(k + 2, last, method .. '()') }, bulk = false }

  return code.hint(f, k, last, 'sequenced', ('List.%s() says this directly. %s'):format(method, WHY), fix)
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not facts.supported('sequenced', f.major, f.preview) then
    return out
  end

  for k, t in ipairs(f.toks) do
    if t.t == 'ident' and (f:is(k + 2, 'get') or f:is(k + 2, 'remove')) then
      out[#out + 1] = sequenced(f, k) or nil
    end
  end

  return out
end

return M
