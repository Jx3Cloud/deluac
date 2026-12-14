---@mod java-tools.tools.spring.cloud.resilience Resilience4j instances
---
---@brief [[
---Matches the instance names of `resilience4j.<module>.instances.<name>` in a
---service's config with the names in @CircuitBreaker, @Retry, @RateLimiter,
---@Bulkhead and @TimeLimiter. A name without config runs on the defaults, and config
---nothing uses is dead weight; both get an info diagnostic.
---@brief ]]

local scanner = require('java-tools.java.scanner')

local M = {}

---Annotation name to config module.
M.MODULES = {
  CircuitBreaker = 'circuitbreaker',
  Retry = 'retry',
  RateLimiter = 'ratelimiter',
  Bulkhead = 'bulkhead',
  TimeLimiter = 'timelimiter',
}

---Instance names configured in a service, by module.
---@param svc java-tools.cloud.Service
---@return table<string, table<string, table<string, string>>> module -> name -> settings
function M.configured(svc)
  local out = {}

  for key, value in pairs(svc.props) do
    local module, name, setting = key:match('^resilience4j%.([%w%-]+)%.instances%.([^.]+)%.(.+)$')

    if module then
      module = module:gsub('%-', '')
      out[module] = out[module] or {}
      out[module][name] = out[module][name] or {}
      out[module][name][setting] = value
    end
  end

  return out
end

---@class java-tools.cloud.ResilienceUse
---@field module string
---@field name string
---@field path string
---@field row integer
---@field col integer
---@field label string

---Names used by annotations in a service.
---@param svc java-tools.cloud.Service
---@return java-tools.cloud.ResilienceUse[]
function M.used(svc)
  local index = require('java-tools.java.index')

  if not index.is_built(svc.root) then
    return {}
  end

  local out = {}

  for _, list in pairs(index.model(svc.root).types) do
    for _, entry in ipairs(list) do
      if vim.startswith(entry.path, svc.dir .. '/') then
        local t = entry.type
        local holders = { { anns = t.annotations, label = t.name } }

        for _, m in ipairs(t.methods) do
          table.insert(holders, { anns = m.annotations, label = t.name .. '.' .. m.name })
        end

        for _, h in ipairs(holders) do
          for _, a in ipairs(h.anns) do
            local module = M.MODULES[a.name]
            local name = module and scanner.arg_string(a, 'name')

            if name then
              table.insert(
                out,
                { module = module, name = name, path = entry.path, row = a.row, col = a.col, label = h.label }
              )
            end
          end
        end
      end
    end
  end

  return out
end

---Where an instance is configured: its line in the service's config files.
---@param svc java-tools.cloud.Service
---@param module string
---@param name string
---@return string|nil path, integer row
function M.config_row(svc, module, name)
  local yaml = require('java-tools.tools.spring.cloud.yaml')
  local util = require('java-tools.core.util')

  for _, file in ipairs { 'application.yml', 'application.yaml', 'application.properties' } do
    local path = vim.fs.joinpath(svc.resources, file)
    local text = util.read_file(path)

    if text then
      local lines = vim.split(text, '\n', { plain = true })
      local walked = file:match('properties$') and yaml.walk_properties(lines) or yaml.walk_yaml(lines)
      local prefix = ('resilience4j.%s.instances.%s'):format(module, name)

      for _, l in ipairs(walked) do
        if l.key == prefix or vim.startswith(l.key, prefix .. '.') then
          return path, l.row
        end
      end
    end
  end

  return nil, 0
end

---Markdown describing an instance's settings.
---@param module string
---@param name string
---@param settings table<string, string>|nil
---@return string
function M.describe(module, name, settings)
  if not settings then
    return ('**%s** `%s`\n\nNo `resilience4j.%s.instances.%s` config, so it runs on the defaults.'):format(
      module,
      name,
      module,
      name
    )
  end

  local lines = { ('**%s** `%s`'):format(module, name), '' }
  local keys = vim.tbl_keys(settings)
  table.sort(keys)

  for _, k in ipairs(keys) do
    table.insert(lines, ('- `%s` = `%s`'):format(k, settings[k]))
  end

  return table.concat(lines, '\n')
end

return M
