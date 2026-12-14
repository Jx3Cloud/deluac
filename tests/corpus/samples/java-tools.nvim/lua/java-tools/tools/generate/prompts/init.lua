---@mod java-tools.tools.generate.prompts jdtls generate prompts
---
---@brief [[
---jdtls code actions like "Generate toString()..." don't edit right away. They ask the
---client to show a prompt (fields to include, constructors to call), then send the
---answer back. These are those prompts, as checklist floats and pickers.
---@brief ]]
local commands = require('java-tools.tools.generate.prompts.commands')
local methods = require('java-tools.tools.generate.prompts.methods')
local object = require('java-tools.tools.generate.prompts.object')
local support = require('java-tools.tools.generate.prompts.support')

return {
  blank_rows = support.blank_rows,
  to_string = object.to_string,
  hash_code_equals = object.hash_code_equals,
  constructors = object.constructors,
  delegate_methods = methods.delegate_methods,
  override_methods = methods.override_methods,
  accessors = methods.accessors,
  choose_imports = commands.choose_imports,
  show_locations = commands.show_locations,
  apply_workspace_edit = commands.apply_workspace_edit,
}
