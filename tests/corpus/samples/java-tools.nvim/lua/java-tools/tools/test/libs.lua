---@mod java-tools.tools.test.libs test libraries of a project
---
---@brief [[
---Which JUnit a project writes its tests with, read from its build files. Mockito and AssertJ are
---plain features of |java-tools.project|, `uses.mockito` and `uses.assertj`.
---@brief ]]

local M = {}

---Whether the build names JUnit 4 and the project has not moved to JUnit 6 either.
---@param p java-tools.Project
---@return boolean
function M.junit4(p)
  local found = p.text:find('<artifactId>junit</artifactId>', 1, true)
    or p.text:find('junit:junit', 1, true)
    or p.text:find('junit-vintage', 1, true)

  return found ~= nil and (p.versions.junit or 0) < 6
end

---The JUnit tests are written with. A build that names JUnit 4 and no Jupiter, on a Boot version before 3,
---writes JUnit 4. Everything else, a build that names nothing included, writes JUnit 5.
---@param p java-tools.Project
---@return 'junit4'|'junit5'
function M.flavour(p)
  if not M.junit4(p) or p.text:find('junit-jupiter', 1, true) or (p.versions.boot or 0) >= 3 then
    return 'junit5'
  end

  return 'junit4'
end

return M
