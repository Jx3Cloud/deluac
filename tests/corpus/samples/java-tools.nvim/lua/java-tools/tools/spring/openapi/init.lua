---@mod java-tools.tools.spring.openapi OpenAPI with springdoc and OpenAPI Generator
---
---@brief [[
---The spec comes from springdoc, the code from OpenAPI Generator. This tool finds,
---compares and uses what they produce. See |java-tools.tools.spring.openapi.source| for where
---the spec is looked for.
---
---Actions (`:Java openapi {action}`), keys under the prefix:
---  spec       o o   Open the project's spec: from the running app, else the newest file
---  preview    o p   The spec of the endpoint under the cursor, or of this controller
---  diff       o d   Compare the app's spec with a spec file in the project
---  save       o s   Save the app's spec to a file, YAML or JSON
---  build      o b   Write the spec at build time with springdoc's Maven or Gradle plugin
---  springdoc  o a   Add springdoc to the project
---  http       o h   An .http file with a request for every endpoint
---  generate   o g   Controller interfaces and models from a spec, with OpenAPI Generator
---  validate   o v   Lint a spec with Redocly, when `redocly` is installed
---@brief ]]

local M = {
  desc = 'OpenAPI: springdoc specs, diffs, .http files, OpenAPI Generator',
}

---An action that loads its implementation when it is first used.
---@param name string
---@return fun(args: string[])
local function run(name)
  return function(args)
    require('java-tools.tools.spring.openapi.actions')[name](args)
  end
end

M.actions = {
  spec = {
    desc = 'Open the OpenAPI spec of the running app, or the newest spec file',
    impl = run('spec'),
  },
  preview = {
    desc = 'OpenAPI of the endpoint under the cursor, or of this controller',
    impl = run('preview'),
  },
  diff = {
    desc = "Compare the app's spec with a spec file in the project",
    impl = run('diff'),
  },
  save = {
    desc = "Save the running app's spec as YAML, or JSON for a .json name",
    impl = run('save'),
  },
  build = {
    desc = "Write the spec at build time with springdoc's Maven or Gradle plugin",
    impl = run('build'),
  },
  springdoc = {
    desc = 'Add springdoc to the project, from Maven Central',
    impl = run('springdoc'),
  },
  http = {
    desc = 'Write an .http file with a request for every endpoint',
    impl = run('http'),
  },
  generate = {
    desc = 'Controller interfaces and models from a spec, with OpenAPI Generator',
    impl = run('generate'),
  },
  validate = {
    desc = 'Lint a spec file with Redocly',
    impl = run('validate'),
  },
}

M.keys = {
  { 'oo', 'spec' },
  { 'op', 'preview' },
  { 'od', 'diff' },
  { 'os', 'save' },
  { 'ob', 'build' },
  { 'oa', 'springdoc' },
  { 'oh', 'http' },
  { 'og', 'generate' },
  { 'ov', 'validate' },
}

return M
