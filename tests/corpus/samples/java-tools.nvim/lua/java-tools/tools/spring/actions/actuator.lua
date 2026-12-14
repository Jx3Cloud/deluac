---@mod java-tools.tools.spring.actions.actuator Spring actuator data
---
---@brief [[
---Shows data of the running app from its Actuator endpoints in a scratch buffer.
---@brief ]]

local async = require('java-tools.core.async')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')
local config = require('java-tools.tools.spring.actions.config')

local M = {}

---Shows actuator data of the running app: health, beans, mappings, env, configprops,
---loggers, metrics. Metrics ask which one, then show its measurements.
---@param root string
---@param what? string
function M.actuator(root, what)
  async.run(function()
    local base = ('http://localhost:%s%s/actuator'):format(
      config.port(root),
      require('java-tools.tools.flyway.schema').app_property(root, 'server.servlet.context-path') or ''
    )
    local endpoints = {
      'health',
      'metrics',
      'env',
      'beans',
      'mappings',
      'configprops',
      'loggers',
      'info',
      'threaddump',
      'scheduledtasks',
      'caches',
      'conditions',
    }

    what = what or ui.pick_one(endpoints, 'Actuator endpoint')

    if not what then
      return
    end

    local body, err = async.await(util.http, base .. '/' .. what)

    if not body then
      util.error(
        ('Could not reach %s/%s: %s. Is the app running with actuator endpoints exposed?'):format(base, what, err)
      )
      return
    end

    local data = util.json(body)

    if what == 'metrics' and data and data.names then
      table.sort(data.names)
      local name = ui.pick_one(data.names, 'Metric')

      if not name then
        return
      end

      body = async.await(util.http, base .. '/metrics/' .. name)
      data = util.json(body)

      if data then
        local lines = { '# ' .. name, '', data.description or '', '' }

        for _, mm in ipairs(data.measurements or {}) do
          local v = mm.value

          if data.baseUnit == 'bytes' and type(v) == 'number' then
            v = ('%s (%.1f MiB)'):format(v, v / 1048576)
          end

          lines[#lines + 1] = ('%-14s %s %s'):format(mm.statistic, tostring(v), data.baseUnit or '')
        end

        for _, tag in ipairs(data.availableTags or {}) do
          lines[#lines + 1] = ''
          lines[#lines + 1] = ('tag %s: %s'):format(tag.tag, table.concat(tag.values, ', '))
        end

        util.scratch('java-tools://actuator/' .. name, lines, { filetype = 'markdown' })
        return
      end
    end

    local text = body

    if vim.fn.executable('jq') == 1 then
      text = async.await(require('java-tools.core.exec').run, { 'jq', '.' }, { stdin = body, timeout = 5000 }) or body
    end

    util.scratch('java-tools://actuator/' .. what, util.lines(text), { filetype = 'json' })
  end)
end

return M
