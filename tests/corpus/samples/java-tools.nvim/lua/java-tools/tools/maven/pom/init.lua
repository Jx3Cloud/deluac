---@mod java-tools.tools.maven.pom pom.xml reading and editing
---
---@brief [[
---Reads a pom.xml without an XML library and edits it the way a person would:
---one changed line, or a block inserted with the file's own indentation. Comments,
---blank lines and formatting elsewhere stay as they are.
---
---Every edit is a |java-tools.pom.Edit| on lines, so it can go to a loaded buffer
---(undoable) or to the file on disk.

local xml = require('java-tools.tools.maven.pom.parse')
local read = require('java-tools.tools.maven.pom.read')
local edit = require('java-tools.tools.maven.pom.edit')
local deps = require('java-tools.tools.maven.pom.deps')

return {
  parse = xml.parse,
  child = xml.child,
  child_text = xml.child_text,
  find = xml.find,
  read = read.read,
  resolve = read.resolve,
  indent_unit = edit.indent_unit,
  set_text = edit.set_text,
  apply = edit.apply,
  dependency_lines = deps.dependency_lines,
  find_dep = deps.find_dep,
  add_dependency = deps.add_dependency,
  add_managed = deps.add_managed,
  remove_dependency = deps.remove_dependency,
  set_version = deps.set_version,
}
