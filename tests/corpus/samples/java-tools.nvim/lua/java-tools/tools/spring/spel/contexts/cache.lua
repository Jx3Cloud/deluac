---@mod java-tools.tools.spring.spel.contexts.cache caching expressions
---
---@brief [[
---key, condition and unless of @Cacheable, @CachePut and @CacheEvict, also inside
---@Caching. What they can use follows "Available Caching SpEL Evaluation Context" in
---https://docs.spring.io/spring-framework/reference/integration/cache/annotations.html
---@brief ]]

local M = { name = 'cache' }

local EXPR = 'expression'

M.annotations = {
  Cacheable = { key = EXPR, condition = EXPR, unless = EXPR },
  CachePut = { key = EXPR, condition = EXPR, unless = EXPR },
  CacheEvict = { key = EXPR, condition = EXPR },
}

local PROPERTIES = {
  methodName = 'The name of the method being invoked, like `#root.methodName`.',
  method = 'The method being invoked, like `#root.method.name`.',
  target = 'The target object being invoked.',
  targetClass = 'The class of the target being invoked.',
  args = 'The arguments used for invoking the target, like `#root.args[0]`.',
  caches = 'The caches the current method runs against, like `#root.caches[0].name`.',
}

local RESULT = 'The result of the method call: the value to cache, or the value evaluated for eviction.'

---@param project java-tools.Project
---@return boolean
function M.applies(project)
  return project.uses.spring_boot == true or project.text:find('spring-context', 1, true) ~= nil
end

---Whether `#result` is set for this attribute, per the caching docs: in unless, in
---every @CachePut expression, and in @CacheEvict unless it runs before the call.
---@param site java-tools.spel.Site
---@return boolean
local function has_result(site)
  local ann = site.ann.name

  if site.attr == 'unless' or ann == 'CachePut' then
    return true
  end

  if ann == 'CacheEvict' then
    local before = site.ann.args.beforeInvocation
    return not (before and before.kind == 'expr' and before.value == 'true')
  end

  return false
end

---@param site java-tools.spel.Site
---@return java-tools.spel.Scope
function M.scope(site)
  local scope = {
    functions = {},
    properties = PROPERTIES,
    variables = {},
    params = true,
    strict = true,
  }

  if has_result(site) then
    scope.variables.result = RESULT
  else
    scope.unavailable = {
      result = "'#result' is only set in unless, in @CachePut, and in @CacheEvict when beforeInvocation is false",
    }
  end

  return scope
end

return M
