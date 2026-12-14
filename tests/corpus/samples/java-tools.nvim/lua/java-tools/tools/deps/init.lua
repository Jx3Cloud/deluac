---@mod java-tools.tools.deps dependency audit and licenses
---
---@brief [[
---Reports on the dependencies of a Maven or Gradle project, transitive ones included:
---
---  `:Java deps audit`     known vulnerabilities from OSV, in the quickfix window
---  `:Java deps licenses`  the license of every artifact, grouped, with the ones on
---                         `tools.maven.licenses.deny` flagged
---
---Findings also show in the build files as diagnostics with a fix, see
---|java-tools.tools.maven.audit|.
---@brief ]]

local BUILD_FT = { 'java', 'xml', 'groovy', 'kotlin', 'toml' }

return {
  desc = 'Dependency vulnerabilities and licenses',
  actions = {
    audit = {
      desc = 'List the known vulnerabilities of the dependencies, from OSV',
      ft = BUILD_FT,
      impl = function()
        require('java-tools.tools.maven.audit.report').open()
      end,
    },
    licenses = {
      desc = 'Report the licenses of the resolved dependencies, flagging denied ones',
      ft = BUILD_FT,
      impl = function()
        require('java-tools.tools.maven.licenses').open()
      end,
    },
  },
}
