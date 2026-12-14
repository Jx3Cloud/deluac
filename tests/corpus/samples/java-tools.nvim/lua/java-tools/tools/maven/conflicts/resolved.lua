---@mod java-tools.tools.maven.conflicts.resolved the artifacts a build resolves
---
---@brief [[
---Flattens the dependency trees of a Maven or Gradle build into the list of artifacts it
---resolves, each with the declared dependency that pulls it in. The audit and the license
---report read it, so they see transitive artifacts the way the build does.
---@brief ]]

local M = {}

---@class java-tools.Resolved
---@field g string
---@field a string
---@field v string version the build uses
---@field direct string `group:artifact` of the declared dependency it comes through, its own id when declared
---@field module string|nil Maven artifactId or Gradle project path of the module it belongs to

---@param roots java-tools.DepNode[] one tree per module
---@return java-tools.Resolved[]
function M.from_maven(roots)
  local out = {}

  require('java-tools.tools.maven.tree').walk(roots, function(node, parents)
    if not node.omitted then
      local top = parents[2] or node

      table.insert(out, { g = node.g, a = node.a, v = node.v, direct = top.g .. ':' .. top.a, module = parents[1].a })
    end
  end)

  return out
end

---@param roots java-tools.GradleDepNode[]
---@param module string project path the tree belongs to
---@return java-tools.Resolved[]
function M.from_gradle(roots, module)
  local out = {}

  local function go(nodes, direct)
    for _, n in ipairs(nodes) do
      -- A module's own dependencies are resolved in that module's tree.
      if not (n.project or n.failed or not n.v) then
        local id = direct or (n.g .. ':' .. n.a)

        table.insert(out, { g = n.g, a = n.a, v = n.v, direct = id, module = module })
        go(n.children, id)
      end
    end
  end

  go(roots, nil)

  return out
end

return M
