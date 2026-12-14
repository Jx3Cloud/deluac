---@mod java-tools.tools.spring.spel.contexts.events event listener conditions
---
---@brief [[
---condition of @EventListener and @TransactionalEventListener. The root object has
---the event and the arguments, and the method's parameters are variables, per
---"Annotation-based Event Listeners" in
---https://docs.spring.io/spring-framework/reference/core/beans/context-introduction.html
---@brief ]]

local M = { name = 'events' }

M.annotations = {
  EventListener = { condition = 'expression' },
  TransactionalEventListener = { condition = 'expression' },
}

local PROPERTIES = {
  event = 'The event being handled, like `#root.event` or `event`.',
  args = 'The arguments of the listener method, like `#root.args[0]`.',
}

---@param project java-tools.Project
---@return boolean
function M.applies(project)
  return project.uses.spring_boot == true or project.text:find('spring-context', 1, true) ~= nil
end

---@return java-tools.spel.Scope
function M.scope()
  return { functions = {}, properties = PROPERTIES, variables = {}, params = true, strict = true }
end

return M
