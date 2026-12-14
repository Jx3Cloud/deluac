---@mod java-tools.tools.spring.openapi.actions.setup OpenAPI setup actions
---
---@brief [[
---Adds springdoc to the project and writes the spec at build time.
---@brief ]]

local common = require('java-tools.tools.spring.openapi.actions.common')
local source = require('java-tools.tools.spring.openapi.source')
local util = require('java-tools.core.util')

local M = {}

function M.build()
  local r = common.root()
  local plugins = require('java-tools.tools.spring.openapi.plugins')

  if plugins.configured(r) then
    return plugins.run(r)
  end

  local docs_url = source.base_urls(r)[1] .. source.docs_path(r)

  vim.ui.select({ 'Add the springdoc build plugin, then run it', 'Cancel' }, {
    prompt = 'The build has no springdoc plugin',
  }, function(choice)
    if choice and choice:match('^Add') then
      plugins.add(r, docs_url, function(ok)
        if ok then
          plugins.run(r)
        end
      end)
    end
  end)
end

function M.springdoc()
  local r = common.root()

  if source.has_springdoc(r) then
    util.notify('The project already has springdoc')
    return
  end

  local build = require('java-tools.core.project').get(r).build
  local artifact = source.springdoc_artifact(r)

  if build == 'maven' then
    require('java-tools.tools.maven.actions').add { artifact }
  elseif build == 'gradle' then
    require('java-tools.tools.gradle.actions').add { artifact }
  else
    util.error('Not a Maven or Gradle project')
  end
end

return M
