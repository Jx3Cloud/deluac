---@mod java-tools.tools.ssr.catalog.optional Optional fixes
---
---@brief [[
---Ternaries and ifs around `isPresent()` that `orElse`, `orElseGet` and `ifPresent` say
---shorter. Every rule needs jdtls to know the name is an Optional.
---@brief ]]

local guards = require('java-tools.tools.ssr.catalog.guards')

local OPTIONAL = { regex = guards.PURE, type = guards.OPTIONAL }

local function plain(m)
  return guards.is_value(m)
end

local function lazy(m)
  return guards.is_value(m) and guards.lambda_ok(m, m.binds.d)
end

-- The consumer rules share these: one statement, the element read once, nothing else changes.
local function consumer(m)
  local o = m.binds.o

  return m.next ~= 'else'
    and guards.count(m.text, o) == 2
    and guards.count(m.method, 'value') == 0
    and guards.lambda_ok(m, m.text)
end

local NO_CHANGE = { ['not'] = guards.CHANGES }

---An ifPresent rule. `free` is the variable that must not change anything.
local function consumer_rule(search, replace, free)
  return {
    search = search,
    replace = replace,
    constraints = { o = OPTIONAL, [free] = NO_CHANGE },
    filter = consumer,
  }
end

---@type java-tools.ssr.Entry
return {
  id = 'optional-ternary',
  name = 'isPresent() ? get() : default',
  desc = 'orElse says it in one call. A default that is a call or new object goes in orElseGet, so it is'
    .. ' still built only when the Optional is empty. A lone if (o.isPresent()) becomes ifPresent',
  types = true,
  rules = {
    {
      search = '$o$.isPresent() ? $o$.get() : $d$',
      replace = '$o$.orElse($d$)',
      constraints = { o = OPTIONAL, d = { regex = guards.EAGER } },
      filter = plain,
    },
    {
      search = '$o$.isPresent() ? $o$.get() : $d$',
      replace = '$o$.orElseGet(() -> $d$)',
      constraints = { o = OPTIONAL, d = { ['not'] = guards.EAGER .. [[\|]] .. guards.CHANGES } },
      filter = lazy,
    },
    consumer_rule('if ($o$.isPresent()) { $f$($o$.get()); }', '$o$.ifPresent(value -> $f$(value));', 'f'),
    consumer_rule('if ($o$.isPresent()) $f$($o$.get());', '$o$.ifPresent(value -> $f$(value));', 'f'),
    consumer_rule(
      'if ($o$.isPresent()) { $o$.get().$m:ident$($a*$); }',
      '$o$.ifPresent(value -> value.$m$($a$));',
      'a'
    ),
    consumer_rule('if ($o$.isPresent()) $o$.get().$m:ident$($a*$);', '$o$.ifPresent(value -> value.$m$($a$));', 'a'),
  },
}
