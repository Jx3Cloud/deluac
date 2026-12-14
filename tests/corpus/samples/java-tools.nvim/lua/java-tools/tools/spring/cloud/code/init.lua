---@mod java-tools.tools.spring.cloud.code microservice links in Java code
---
---@brief [[
---What the in-process server knows in Java files of a workspace of services:
---
---  client methods   go to the controller method they call in the other service,
---                   hover shows it, a path no endpoint serves gets a warning
---  controllers      find the clients of other services that call an endpoint
---  topics           go from a send to its listeners and back, complete topic names,
---                   flag a listened topic nobody sends to
---  service names    complete @FeignClient names and `lb://` URLs, go to the service
---  Resilience4j     complete instance names, go to their config, flag names that
---                   have none
---@brief ]]

local navigate = require('java-tools.tools.spring.cloud.code.navigate')

local M = {}

M.completion = require('java-tools.tools.spring.cloud.code.completion').completion
M.hover = require('java-tools.tools.spring.cloud.code.hover').hover
M.definition = navigate.definition
M.references = navigate.references
M.diagnostics = require('java-tools.tools.spring.cloud.code.diagnostics').diagnostics

return M
