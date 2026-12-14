---@mod java-tools.tools.ssr.catalog.booleans boolean fixes
---
---@brief [[
---`if (c) { return true; } else { return false; }` is `return c;`, and comparing a boolean
---with `true` or `false` says nothing. The inverted forms get a `!`, with parentheses when
---the condition has an operator. `x == true` needs jdtls to prove `x` is a primitive boolean,
---because a Boolean wrapper would throw on null in one form and not the other.
---@brief ]]

local guards = require('java-tools.tools.ssr.catalog.guards')

local THEN_ELSE = {
  'if (%s) { return %s; } else { return %s; }',
  'if (%s) return %s; else return %s;',
}

-- Without an else, the second return belongs to the same block as the if.
local THEN_RETURN = {
  'if (%s) { return %s; } return %s;',
  'if (%s) return %s; return %s;',
}

local COND = '$c:any$'

---The rules of one return pair. A condition goes to exactly one of the inverted rules.
local function pair(shapes, first, second, filter)
  local out = {}

  for _, shape in ipairs(shapes) do
    local function rule(cond, replace, constraint)
      out[#out + 1] = {
        search = shape:format(cond, first, second),
        replace = replace,
        constraints = constraint and { c = constraint },
        filter = filter,
      }
    end

    if first == 'true' then
      rule(COND, 'return $c$;')
    else
      rule('!' .. COND, 'return $c$;', { regex = guards.CHAIN })
      rule(COND, 'return !$c$;', { regex = guards.CHAIN })
      rule(COND, 'return !($c$);', { ['not'] = guards.NEGATED_CHAIN })
    end
  end

  return out
end

local list = pair(THEN_ELSE, 'true', 'false')
vim.list_extend(list, pair(THEN_ELSE, 'false', 'true'))
vim.list_extend(list, pair(THEN_RETURN, 'true', 'false', guards.starts_statement))
vim.list_extend(list, pair(THEN_RETURN, 'false', 'true', guards.starts_statement))

local PRIMITIVE = { regex = guards.CHAIN, type = guards.BOOLEAN }

vim.list_extend(list, {
  { search = '$x$ == true', replace = '$x$', constraints = { x = PRIMITIVE } },
  {
    search = '$x$ == false',
    replace = '!$x$',
    constraints = { x = PRIMITIVE },
    filter = function(m)
      return m.prev ~= '!'
    end,
  },
})

---@type java-tools.ssr.Entry
return {
  id = 'boolean-return',
  name = 'if (c) return true else return false',
  desc = 'return c; says it in one line, return !c; for the inverted form. Also x == true to x and x == false'
    .. ' to !x, only when jdtls says x is a primitive boolean. A Boolean wrapper would change what null does',
  types = true,
  rules = list,
}
