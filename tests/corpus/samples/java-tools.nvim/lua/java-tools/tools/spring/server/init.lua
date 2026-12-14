---@mod java-tools.tools.spring.server the Spring Boot language server
---
---@brief [[
---Runs the Spring Boot Language Server from vscode-spring-boot as `spring-boot`, only in
---projects that depend on Spring Boot. It gives properties and YAML completion, hover
---and validation, bean and endpoint symbols, @Value and SpEL support, and Boot hints in
---Java.
---
---It learns the classpath through jdtls: jdtls loads Spring's bundle, asks the editor
---to run `vscode-spring-boot.ls.start`, and the server then registers classpath
---listeners that are forwarded to jdtls. Its questions about Java types (`sts/javaType`
---and friends) are answered by jdtls too.
---
---Fields this plugin does not set can come from `vim.lsp.config('spring-boot', ...)`.
---@brief ]]

local base = require('java-tools.tools.spring.server.base')
local handlers = require('java-tools.tools.spring.server.handlers')
local launch = require('java-tools.tools.spring.server.launch')
local queries = require('java-tools.tools.spring.server.queries')
local util = require('java-tools.core.util')

local M = {}

M.NAME = base.NAME
M.client = base.client
M.execute = base.execute
M.settings = launch.settings

local registered = false

---Registers the `spring-boot` config. It attaches to Java buffers and to the
---application properties and YAML files of Spring Boot projects.
function M.register()
  if registered then
    return
  end

  registered = true

  local ours = {
    filetypes = { 'java', 'yaml', 'jproperties' },
    cmd = function(dispatchers)
      local c = launch.cmd()

      if not c then
        error('The Spring Boot language server is not installed. Run :Java install spring_boot')
      end

      return vim.lsp.rpc.start(require('java-tools.core.guard').wrap(c), dispatchers)
    end,
    root_dir = function(buf, on_dir)
      local path = vim.api.nvim_buf_get_name(buf)

      if path == '' or path:match('^%a+://') then
        return
      end

      local ft = vim.bo[buf].filetype

      if (ft == 'yaml' and not base.is_app_yml(path)) or (ft == 'jproperties' and not base.is_app_props(path)) then
        return
      end

      local root = require('java-tools.core.jdtls').root(path)

      if require('java-tools.core.project').get(root).uses.spring_boot then
        on_dir(root)
      end
    end,
    get_language_id = function(buf, ft)
      local path = vim.api.nvim_buf_get_name(buf)

      if ft == 'yaml' and base.is_app_yml(path) then
        return 'spring-boot-properties-yaml'
      elseif ft == 'jproperties' and base.is_app_props(path) then
        return 'spring-boot-properties'
      end

      return ft
    end,
    init_options = { enableJdtClasspath = false },
    settings = launch.settings(),
    capabilities = vim.tbl_deep_extend(
      'force',
      require('java-tools.core.jdtls').capabilities(),
      { workspace = { executeCommand = { dynamicRegistration = false } } }
    ),
    before_init = function(params, cfg)
      params.initializationOptions = params.initializationOptions or {}
      params.initializationOptions.workspaceFolders = cfg.root_dir and { vim.uri_from_fname(cfg.root_dir) } or nil
    end,
    on_init = function(client)
      client:notify('workspace/didChangeConfiguration', { settings = launch.settings() })
      queries.skip_queries(client)
    end,
    handlers = handlers.handlers,
    -- One server for every Spring project, like VS Code.
    reuse_client = function(client, cfg)
      return client.name == cfg.name
    end,
  }

  local others = vim.lsp.config[base.NAME] or {}
  vim.lsp.config(base.NAME, vim.tbl_deep_extend('force', others, ours))
end

---Starts the server for Spring Boot projects, installing it the first time.
function M.enable()
  require('java-tools.core.install').with('spring_boot', function(path)
    if not path then
      return
    end

    M.register()

    if not vim.lsp.is_enabled(base.NAME) then
      vim.lsp.enable(base.NAME)
    end

    -- jdtls started before the bundle was there: restart it once so Spring's bundle loads.
    local tool = require('java-tools.tools.spring')

    if not tool.bundled and #vim.lsp.get_clients { name = 'jdtls' } > 0 and not M.restarted then
      M.restarted = true
      util.notify('Restarting jdtls to load the Spring Boot extension')
      require('java-tools.core.jdtls').restart()
    end
  end)
end

return M
