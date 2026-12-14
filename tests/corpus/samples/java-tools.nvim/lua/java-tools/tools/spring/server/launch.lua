---@mod java-tools.tools.spring.server.launch Spring server launch
---
---@brief [[
---The command line that starts the server and the settings it reads.
---@brief ]]

local config = require('java-tools.config.internal')
local util = require('java-tools.core.util')

local M = {}

---The command that starts the server, or nil.
---@return string[]|nil
function M.cmd()
  local dir = require('java-tools.core.install').path('spring_boot')

  if not dir then
    return nil
  end

  local ls = vim.fs.joinpath(dir, 'extension', 'language-server')
  local jar = vim.fn.glob(vim.fs.joinpath(ls, 'spring-boot-language-server*.jar'), true, true)[1]
  local java = require('java-tools.core.runtimes').server_java()

  if not jar or not java then
    return nil
  end

  local opts = config.tool('spring')
  local log = opts.log_file or (util.is_win and 'NUL' or '/dev/null')
  local c = {
    java,
    '-XX:TieredStopAtLevel=1',
    '-XX:+AutoCreateSharedArchive',
    '-XX:SharedArchiveFile='
      .. vim.fs.joinpath(vim.fn.stdpath('cache') --[[@as string]], 'java-tools', 'spring-boot.jsa'),
    '-Xms64m',
    '-Xmx' .. (opts.memory or '1G'),
    -- The server idles most of the time, so the smallest collector fits it best.
    '-XX:+UseSerialGC',
    '-Djdk.util.zip.disableZip64ExtraFieldValidation=true',
    '-Dsts.lsp.client=vscode',
    '-Dsts.log.file=' .. log,
    '-Dspring.config.location=classpath:/application.properties',
    '-Dspring.profiles.active=file-logging',
    '-Dlogging.file.name=' .. log,
    '-Dlogging.level.root=' .. (opts.log_level or 'warn'),
  }

  -- The server talks over stdio. Its embedded web server only serves an MCP endpoint
  -- for AI agents, so it stays off unless `tools.spring.mcp = true`, and then only on localhost.
  if opts.mcp then
    table.insert(c, '-Dserver.address=127.0.0.1')
  else
    vim.list_extend(c, { '-Dspring.main.web-application-type=none', '-Dspring.ai.mcp.server.enabled=false' })
  end

  vim.list_extend(c, opts.jvm_args or {})
  vim.list_extend(c, { '-jar', jar })

  return c
end

---Settings the server reads. `jpql` is off since the jpa tool checks queries against
---the entities; turn it back on with `tools.spring.jpql = true`.
---@return table
function M.settings()
  local opts = config.tool('spring')

  return vim.tbl_deep_extend('force', {
    ['boot-java'] = {
      jpql = opts.jpql == true,
      ['support-spring-xml-config'] = { on = false },
      ['scan-java-test-sources'] = { on = false },
      ['modulith-project-tracking'] = true,
      java = {
        ['beans-structure-tree'] = true,
        reconcilers = true,
        completions = { ['inject-bean'] = true },
        ['codelens-over-query-methods'] = true,
        ['codelens-web-configs-on-controller-classes'] = true,
      },
      properties = { completions = { ['elide-prefix'] = false } },
      cron = { ['inlay-hints'] = true },
      -- Off like in VS Code: the server would otherwise open an MCP port nobody asked for.
      ai = { ['mcp-server-enabled'] = opts.mcp == true },
      validation = { java = { reconcilers = true } },
    },
    ['spring-boot'] = { ls = { problem = {} } },
  }, opts.settings or {})
end

return M
