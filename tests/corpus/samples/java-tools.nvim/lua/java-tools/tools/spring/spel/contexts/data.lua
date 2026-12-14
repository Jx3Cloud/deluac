---@mod java-tools.tools.spring.spel.contexts.data expressions in Spring Data queries
---
---@brief [[
---`:#{...}`, `?#{...}` and `#{...}` inside a Spring Data @Query: `#entityName`, method
---parameters by name, and the security expressions when spring-security-data is on
---the classpath. See "Using SpEL Expressions" in
---https://docs.spring.io/spring-data/jpa/reference/jpa/query-methods.html
---@brief ]]

local M = { name = 'data' }

M.annotations = {
  Query = { value = 'query' },
}

---@param project java-tools.Project
---@return boolean
function M.applies(project)
  return project.uses.jpa == true or project.text:find('data-jdbc', 1, true) ~= nil
end

---@param site java-tools.spel.Site
---@return java-tools.spel.Scope
function M.scope(site)
  local variables = {
    entityName = 'The entity name of the repository, so a query keeps working when the entity is renamed.',
  }
  local properties = {}

  if site.root and require('java-tools.core.project').get(site.root).text:find('spring-security-data', 1, true) then
    properties.principal = 'The current principal, from spring-security-data.'
  end

  return { functions = {}, properties = properties, variables = variables, params = true }
end

return M
