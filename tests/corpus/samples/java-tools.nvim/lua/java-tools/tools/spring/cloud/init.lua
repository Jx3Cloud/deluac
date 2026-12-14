---@mod java-tools.tools.spring.cloud microservices
---
---@brief [[
---Spring Cloud and microservices across the services of a workspace: sibling Spring
---Boot builds under one folder, or applications that are modules of one build.
---
---  HTTP clients   @FeignClient and @HttpExchange methods go to the controller they
---                 call in the other service; controllers find their callers; a client
---                 path no endpoint serves gets a warning; paths and service names
---                 complete, `lb://orders` included
---  Gateway        routes in application.yml: `lb://` services, predicates and
---                 filters with their arguments, Path= values from the target's
---                 endpoints, and routes that reach no endpoint
---  Messaging      Kafka, RabbitMQ, JMS and Cloud Stream: from a send to its listeners
---                 and back, topic completion, listened topics nobody sends to
---  Config         spring.config.import values, Cloud Stream binding names from
---                 Function / Consumer / Supplier beans, Resilience4j instances
---                 checked against @CircuitBreaker, @Retry, @RateLimiter both ways
---
---It wakes up only in Spring Boot projects that use Spring Cloud, Kafka, RabbitMQ or
---Resilience4j, or that sit next to other services.
---
---Actions (`:Java cloud {action}`):
---  services   Panel of services: ports, endpoints, running state   <leader>jcs
---  endpoints  Endpoints of every service                           <leader>jce
---  topics     Topics with their producers and consumers            <leader>jct
---
---Groups of services start together with `:Java run group`.
---@brief ]]

local M = {
  desc = 'Microservices: Feign and HTTP clients, Gateway routes, topics, services panel',
}

-- Build file fragments that make a project worth looking at.
local MARKERS = {
  'spring-cloud',
  'openfeign',
  'spring-kafka',
  'spring-boot-starter-kafka',
  'spring-rabbit',
  'spring-boot-starter-amqp',
  'cloud-stream',
  'resilience4j',
  'spring-boot-starter-restclient',
  'spring-boot-starter-webclient',
}

local wanted_cache = {} ---@type table<string, boolean>

---Whether the cloud tool has anything to do in a project. Cached per root.
---@param root string
---@return boolean
function M.wanted(root)
  if wanted_cache[root] ~= nil then
    return wanted_cache[root]
  end

  local project = require('java-tools.core.project').get(root)
  local yes = false

  if project.uses.spring_boot then
    for _, marker in ipairs(MARKERS) do
      if project.text:find(marker, 1, true) then
        yes = true
        break
      end
    end

    yes = yes or #require('java-tools.tools.spring.cloud.workspace').get(root).services >= 2
  end

  wanted_cache[root] = yes

  return yes
end

local function root()
  return require('java-tools.core.project').root_of(0)
end

local FT = { 'java', 'yaml', 'jproperties' }

---Picks an endpoint of any service and jumps to it.
local function pick_endpoint()
  local ws = require('java-tools.tools.spring.cloud.workspace').get(root())
  local items = {}

  for _, svc in ipairs(ws.services) do
    for _, ep in ipairs(require('java-tools.tools.spring.cloud.endpoints').of(svc)) do
      table.insert(items, ep)
    end
  end

  vim.ui.select(items, {
    prompt = 'Endpoint',
    format_item = function(ep)
      return ('%-14s %-6s %s'):format(ep.service.name, ep.verb, ep.path)
    end,
  }, function(ep)
    if ep then
      vim.cmd.edit(vim.fn.fnameescape(ep.mapping.path_file))
      pcall(vim.api.nvim_win_set_cursor, 0, { ep.mapping.method.row + 1, ep.mapping.method.col })
    end
  end)
end

---Picks a topic, then one of its producers or consumers.
local function pick_topic()
  local ws = require('java-tools.tools.spring.cloud.workspace').get(root())
  local topics = require('java-tools.tools.spring.cloud.messaging').topics(ws)
  local names = vim.tbl_keys(topics)
  table.sort(names)

  vim.ui.select(names, {
    prompt = 'Topic',
    format_item = function(t)
      return ('%-32s %d producers  %d consumers'):format(t, #topics[t].producers, #topics[t].consumers)
    end,
  }, function(topic)
    if not topic then
      return
    end

    local list = vim.list_extend(vim.list_slice(topics[topic].producers), topics[topic].consumers)

    vim.ui.select(list, {
      prompt = topic,
      format_item = function(m)
        return ('%-9s %-14s %s'):format(m.role, m.service.name, m.label)
      end,
    }, function(m)
      if m then
        vim.cmd.edit(vim.fn.fnameescape(m.path))
        pcall(vim.api.nvim_win_set_cursor, 0, { m.row + 1, m.col })
      end
    end)
  end)
end

M.actions = {
  services = {
    desc = 'Services of the workspace: ports, endpoints, running state',
    impl = function()
      require('java-tools.tools.spring.cloud.panel').open(root())
    end,
    ft = FT,
  },
  endpoints = { desc = 'Endpoints of every service', impl = pick_endpoint, ft = FT },
  topics = { desc = 'Topics with their producers and consumers', impl = pick_topic, ft = FT },
}

M.keys = {
  { 'cs', 'services', ft = FT },
  { 'ce', 'endpoints', ft = FT },
  { 'ct', 'topics', ft = FT },
}

M.server = setmetatable({ filetypes = { 'java', 'yaml', 'jproperties' } }, {
  -- The provider loads on the first request, not with the plugin.
  __index = function(t, key)
    local fn = require('java-tools.tools.spring.cloud.provider')[key]
    rawset(t, key, fn)
    return fn
  end,
})

return M
