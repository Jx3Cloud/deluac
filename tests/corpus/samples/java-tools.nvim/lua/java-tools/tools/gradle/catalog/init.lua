---@mod java-tools.tools.gradle.catalog version catalog accessors
---
---@brief [[
---What `libs.` means in a build script: every library, bundle, plugin and version
---of a version catalog has the accessor Gradle generates for its alias. The
---separators `-`, `_` and `.` all become dots, so `spring-boot-starter-web`,
---`spring_boot_starter_web` and `spring.boot.starter.web` are `libs.spring.boot.starter.web`,
---and bundles, plugins and versions live under `libs.bundles`, `libs.plugins` and
---`libs.versions`.
---
---`libs` is gradle/libs.versions.toml unless the settings say otherwise, and the settings
---can declare more catalogs under their own names, like `tools.foo.bar`. A catalog imported
---from a published artifact cannot be read here, so nothing under its name is ever reported
---as unknown.
---
---This module resolves accessors and answers completion, hover, go to definition
---and diagnostics for them in build scripts.
---@brief ]]

local editor = require('java-tools.tools.gradle.catalog.editor')
local model = require('java-tools.tools.gradle.catalog.model')

return {
  bundles = model.bundles,
  read = model.read,
  resolve = model.resolve,
  completion = editor.completion,
  definition = editor.definition,
  hover = editor.hover,
  diagnostics = editor.diagnostics,
}
