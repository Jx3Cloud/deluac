---@mod java-tools.tools.spring.server.handlers Spring server handlers
---
---@brief [[
---Answers what the Spring Boot server asks the editor: Java type questions go to
---jdtls, classpath listeners are forwarded, and settings are sent again once the
---classpath settles.
---@brief ]]

local util = require('java-tools.core.util')
local base = require('java-tools.tools.spring.server.base')
local launch = require('java-tools.tools.spring.server.launch')

local M = {}

---Runs a jdtls command and waits a bounded time for it, since the server asked and
---needs an answer. The command itself keeps running when the wait gives up.
---@param command string
---@param args any
---@param timeout integer
---@return any
local function jdtls_sync(command, args, timeout)
  local client = require('java-tools.core.jdtls').client()

  if not client then
    return vim.NIL
  end

  local done, result = false, nil

  ---@diagnostic disable-next-line: param-type-mismatch
  client:request('workspace/executeCommand', { command = command, arguments = args }, function(err, res)
    done = true
    result = not err and res or nil
  end)

  vim.wait(timeout, function()
    return done
  end, 5)

  return result == nil and vim.NIL or result
end

local JAVA_DATA = {
  ['sts/javaType'] = 'sts.java.type',
  ['sts/javadocHoverLink'] = 'sts.java.javadocHoverLink',
  ['sts/javaLocation'] = 'sts.java.location',
  ['sts/javadoc'] = 'sts.java.javadoc',
  ['sts/javaSearchTypes'] = 'sts.java.search.types',
  ['sts/javaSearchPackages'] = 'sts.java.search.packages',
  ['sts/javaSubTypes'] = 'sts.java.hierarchy.subtypes',
  ['sts/javaSuperTypes'] = 'sts.java.hierarchy.supertypes',
  ['sts/javaCodeComplete'] = 'sts.java.code.completions',
  ['sts/project/gav'] = 'sts.project.gav',
}

-- How long the classpath listener waits for jdtls. The server gives up after 10 s.
local LISTENER_TIMEOUT = 8000

---@type table<string, lsp.Handler>
M.handlers = {
  ['sts/highlight'] = function()
    return vim.NIL
  end,
  ['sts/moveCursor'] = function(_, result)
    if result and result.uri and result.position then
      local buf = vim.uri_to_bufnr(result.uri)

      for _, win in ipairs(util.wins_of(buf)) do
        pcall(vim.api.nvim_win_set_cursor, win, { result.position.line + 1, result.position.character })
      end
    end

    return { applied = true }
  end,
  ['sts/progress'] = function()
    return vim.NIL
  end,
  ['sts/liveprocess/connected'] = function()
    return vim.NIL
  end,
  ['sts/addClasspathListener'] = function(_, result)
    local id = result.callbackCommandId

    -- jdtls calls this command with each classpath change; it goes on to our server.
    vim.lsp.commands[id] = function(args)
      base.execute(id, args)
      M.settle()
      return vim.NIL
    end

    return jdtls_sync('sts.java.addClasspathListener', { id }, LISTENER_TIMEOUT)
  end,
  ['sts/removeClasspathListener'] = function(_, result)
    local id = result.callbackCommandId
    vim.lsp.commands[id] = nil
    return jdtls_sync('sts.java.removeClasspathListener', { id }, LISTENER_TIMEOUT)
  end,
  ['workspace/executeClientCommand'] = function(_, params, ctx)
    local fn = vim.lsp.commands[params.command]

    if not fn then
      return vim.lsp.rpc_response_error(
        vim.lsp.protocol.ErrorCodes.MethodNotFound,
        'Unknown command ' .. params.command
      )
    end

    local ok, res = pcall(fn, params.arguments, ctx)
    return ok and (res == nil and vim.NIL or res)
      or vim.lsp.rpc_response_error(vim.lsp.protocol.ErrorCodes.InternalError, tostring(res))
  end,
}

for method, command in pairs(JAVA_DATA) do
  M.handlers[method] = function(_, result)
    return jdtls_sync(command, result, 3000)
  end
end

-- Settings again once a burst of classpath events goes quiet, so projects that arrived
-- after initialize get indexed from source. See spring-boot.nvim's classpath.lua.
local settle_gen = 0
local settle_count = 0

function M.settle()
  if settle_count >= 2 then
    return
  end

  settle_gen = settle_gen + 1
  local gen = settle_gen

  vim.defer_fn(function()
    local client = base.client()

    if gen ~= settle_gen or not client then
      return
    end

    settle_count = settle_count + 1
    client:notify('workspace/didChangeConfiguration', { settings = launch.settings() })
  end, 1500)
end

return M
