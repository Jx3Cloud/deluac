---@mod java-tools.tools.ssr.catalog.iteration Iterator loop fixes
---
---@brief [[
---An Iterator loop that only removes the elements matching a condition is a `removeIf`.
---The element is either read in the condition, once, or in a variable on the line before.
---The collection must be typed (jdtls), the iterator can't be used anywhere else, and the
---condition can't hide a checked exception or capture a variable that changes.
---@brief ]]

local guards = require('java-tools.tools.ssr.catalog.guards')

local HEADS = {
  'for ($I:type$ $it:ident$ = $l$.iterator(); $it$.hasNext();) { %s }',
  '$I:type$ $it:ident$ = $l$.iterator(); while ($it$.hasNext()) { %s }',
}

local INLINE = {
  'if ($c:any$) { $it$.remove(); }',
  'if ($c:any$) $it$.remove();',
}

local LOCAL = {
  '$mods:mods$ $E:type$ $e:ident$ = $it$.next(); if ($c:any$) { $it$.remove(); }',
  '$mods:mods$ $E:type$ $e:ident$ = $it$.next(); if ($c:any$) $it$.remove();',
}

local function next_call(it)
  return (it:gsub('%W', '%%%0')) .. '%s*%.%s*next%s*%(%s*%)'
end

---The iterator shows up in the loop and nowhere else, and the lambda is safe to write.
local function alone(m)
  return guards.count(m.text, m.binds.it) == 4
    and guards.count(m.method, m.binds.it) == 4
    and guards.lambda_ok(m, m.binds.c)
end

local function inline(m)
  local c = m.binds.c

  return alone(m) and c:find(next_call(m.binds.it)) ~= nil and guards.count(m.method, 'item') == 0
end

---The variable has the iterator's own element type, so the lambda reads the same overloads.
local function local_var(m)
  local b = m.binds
  local element = b.I:match('^[%w_.]*Iterator%s*<(.*)>$')

  return alone(m) and element ~= nil and (b.E == element or b.E == 'var')
end

local function rules(shapes, filter, replace)
  local out = {}

  for _, head in ipairs(HEADS) do
    for _, body in ipairs(shapes) do
      out[#out + 1] = {
        search = head:format(body),
        replace = replace,
        constraints = { I = { regex = guards.ITERATOR }, l = { type = guards.COLLECTION } },
        filter = filter,
      }
    end
  end

  return out
end

local function removed(b)
  local lambda = b.c:gsub(next_call(b.it), 'item')

  return ('%s.removeIf(item -> %s);'):format(b.l, lambda)
end

local function removed_var(b)
  return ('%s.removeIf(%s -> %s);'):format(b.l, b.e, b.c)
end

local list = rules(INLINE, inline, removed)
vim.list_extend(list, rules(LOCAL, local_var, removed_var))

---@type java-tools.ssr.Entry
return {
  id = 'remove-if',
  name = 'Iterator loop that removes elements',
  desc = 'collection.removeIf(x -> condition) does the same. Only for a loop whose body is the if and the'
    .. ' remove, with the element read once. Skipped in a method with try or throws, since the condition'
    .. ' could throw a checked exception',
  types = true,
  rules = list,
}
