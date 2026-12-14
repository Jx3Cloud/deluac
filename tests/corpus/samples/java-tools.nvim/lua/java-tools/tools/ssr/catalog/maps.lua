---@mod java-tools.tools.ssr.catalog.maps Map fixes
---
---@brief [[
---`containsKey` then `get` or `put` as one call: `getOrDefault`, `computeIfAbsent` and
---`merge`. The map and the key must be plain names or literals, because the fix reads them
---once where the old code read them two or three times. Every rule needs jdtls to know the
---name is a Map.
---@brief ]]

local guards = require('java-tools.tools.ssr.catalog.guards')

local MAP = { regex = guards.PURE, type = guards.map_type() }
local KEY = { regex = guards.PURE }

---The shapes of a counter that adds one, by the map's value type.
local function counter(value, zero, one, literal)
  return {
    search = '$m$.put($k$, $m$.getOrDefault($k$, $z$) + $one$);',
    replace = '$m$.merge($k$, ' .. literal .. ', ' .. value .. '::sum);',
    constraints = {
      m = { regex = guards.PURE, type = guards.map_type(value) },
      k = KEY,
      z = { regex = zero },
      one = { regex = one },
    },
    filter = guards.is_statement,
  }
end

---Fills a missing list or set, written with or without braces.
local function absent(search)
  return {
    search = search,
    replace = '$m$.computeIfAbsent($k$, k -> new $T$()).$f$($a$);',
    constraints = { m = MAP, k = KEY },
    filter = function(m)
      return guards.starts_statement(m) and guards.count(m.method, 'k') == 0
    end,
  }
end

---@type java-tools.ssr.Entry
return {
  id = 'map-lookup',
  name = 'containsKey with get or put',
  desc = 'getOrDefault, computeIfAbsent and merge do the lookup once. getOrDefault needs a default that is a name,'
    .. ' a literal or a constant, since it is evaluated even when the key is there. computeIfAbsent only takes'
    .. ' new Type() with no arguments',
  types = true,
  rules = {
    {
      search = '$m$.containsKey($k$) ? $m$.get($k$) : $d$',
      replace = '$m$.getOrDefault($k$, $d$)',
      constraints = { m = MAP, k = KEY, d = { regex = guards.EAGER } },
      filter = guards.is_value,
    },
    absent('if (!$m$.containsKey($k$)) { $m$.put($k$, new $T:type$()); } $m$.get($k$).$f:ident$($a*$);'),
    absent('if (!$m$.containsKey($k$)) $m$.put($k$, new $T:type$()); $m$.get($k$).$f:ident$($a*$);'),
    counter('Integer', '^0$', '^1$', '1'),
    counter('Long', '^0[Ll]$', '^1[Ll]\\?$', '1L'),
  },
}
