---@mod java-tools.tools.spring.spel.scope what an expression can use
---
---@brief [[
---A context says what its expressions can reach: functions and properties of the root
---object, `#variables`, and whether method parameters, beans and placeholders work.
---This module completes that with what SpEL itself always offers.
---@brief ]]

local M = {}

---@class java-tools.spel.Function
---@field doc string
---@field min? integer Fewest arguments.
---@field max? integer Most arguments. Nil means any number.
---@field signature? string Shown in completion, like `hasRole(String role)`.

---@class java-tools.spel.Scope
---@field functions table<string, java-tools.spel.Function> Methods of the root object.
---@field properties table<string, string> Properties of the root object, name to docs.
---@field variables table<string, string> `#name` variables, name to docs.
---@field unavailable? table<string, string> Variables of the context that aren't set here, name to why.
---@field unavailable_properties? table<string, string> Root properties of the context that aren't set here, name to
---why.
---@field params? boolean The method's parameters are variables, also as #p0 and #a0.
---@field strict? boolean Names on the root object must be known.
---@field bare_beans? boolean A bare name is a bean, as in @Value("#{myBean.size}").

-- Every evaluation context has these.
M.BUILTIN_VARIABLES = {
  this = 'The object the expression is evaluated against right now, the element inside a selection or projection.',
  root = 'The root object of the evaluation context.',
}

---The variables an expression at a site can name, with their docs.
---@param scope java-tools.spel.Scope
---@param site java-tools.spel.Site
---@return table<string, string>
function M.variables(scope, site)
  local out = vim.tbl_extend('force', {}, M.BUILTIN_VARIABLES, scope.variables or {})

  if scope.params and site.method then
    for i, p in ipairs(site.method.params) do
      out[p.name] = ('Parameter `%s %s` of `%s`'):format(p.type, p.name, site.method.name)
      out['p' .. (i - 1)] = ('Parameter %d, `%s`'):format(i - 1, p.name)
      out['a' .. (i - 1)] = ('Parameter %d, `%s`'):format(i - 1, p.name)
    end
  end

  return out
end

return M
