---@mod java-tools.tools.spring.spel.contexts.value @Value and @ConditionalOnExpression
---
---@brief [[
---@Value("#{...}") holds expressions inside a template, next to ${...} placeholders.
---@ConditionalOnExpression takes an expression, or a template when it has `#{`. A bare
---name there is a bean, and systemProperties and systemEnvironment are always there.
---See "Expressions in Bean Definitions" in
---https://docs.spring.io/spring-framework/reference/core/expressions/beandef.html
---@brief ]]

local M = { name = 'value' }

M.annotations = {
  Value = { value = 'template' },
  ConditionalOnExpression = { value = 'auto' },
}

local PROPERTIES = {
  systemProperties = "The JVM's system properties, like `systemProperties['user.region']`.",
  systemEnvironment = "The process environment, like `systemEnvironment['HOME']`.",
}

---@param project java-tools.Project
---@return boolean
function M.applies(project)
  return project.uses.spring_boot == true or project.text:find('spring-context', 1, true) ~= nil
end

---@return java-tools.spel.Scope
function M.scope()
  return { functions = {}, properties = PROPERTIES, variables = {}, bare_beans = true }
end

return M
