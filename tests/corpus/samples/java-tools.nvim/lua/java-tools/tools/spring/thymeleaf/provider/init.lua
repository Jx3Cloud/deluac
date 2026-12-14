---@mod java-tools.tools.spring.thymeleaf.provider Thymeleaf language features
---
---@brief [[
---Completion, hover and go-to between Spring MVC controllers and Thymeleaf templates:
---
---  - view names in controllers go to their template, and templates back to the
---    controller methods that render them
---  - th:* attributes with docs
---  - ${...} and *{...}: model attributes the matching controllers add, then fields of
---    their type; th:each variables get the element type
---  - #{...} message keys from messages*.properties
---  - @{...} URLs from the request mappings
---  - ~{...}, th:replace and th:insert: templates and their th:fragment names
---@brief ]]

local context = require('java-tools.tools.spring.thymeleaf.provider.context')
local templates = require('java-tools.tools.spring.thymeleaf.provider.templates')

local M = {}

M.template = templates.template
M.view_of = templates.view_of
M.views = templates.views
M.controllers_for = context.controllers_for
M.model_attributes = context.model_attributes
M.completion = require('java-tools.tools.spring.thymeleaf.provider.completion').completion
M.definition = require('java-tools.tools.spring.thymeleaf.provider.definition').definition
M.hover = require('java-tools.tools.spring.thymeleaf.provider.hover').hover

return M
