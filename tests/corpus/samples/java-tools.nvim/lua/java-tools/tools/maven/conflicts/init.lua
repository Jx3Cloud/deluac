---@mod java-tools.tools.maven.conflicts dependency hell, found and fixed
---
---@brief [[
---Finds version conflicts in a Maven or Gradle build and puts them where they come
---from: a diagnostic on the line that declares the dependency pulling the losing
---version, with a hover saying who asks for what and code actions that fix it:
---
---  Maven   pin the version in <dependencyManagement>, or add an <exclusion>
---  Gradle  add a `constraints { }` entry, or `resolutionStrategy.force`
---
---Fixes save the build file and reimport, so the right jar downloads and the
---project recompiles in the background.
---
---The analysis runs `dependency:tree -Dverbose` or `gradle dependencies` in the
---background once per change of the build files (after a save), never while
---typing. Results are cached per project.
---
---Cheap checks run without Maven or Gradle: Spring Boot against the Java version,
---the compiler release against the JDKs installed, and the Gradle wrapper against
---the Java version it runs with.
---
---Parts: analysis (finding conflicts), resolved (the artifacts the build resolves),
---diagnostics (where they show up and the code actions), fixes (the edits and commands)
---and compat (checks that need no build run).
---@brief ]]

local M = {}

for _, part in ipairs { 'analysis', 'diagnostics', 'fixes', 'compat' } do
  for name, value in pairs(require('java-tools.tools.maven.conflicts.' .. part)) do
    M[name] = value
  end
end

return M
