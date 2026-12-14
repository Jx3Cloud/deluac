---@mod java-tools.tools.spring Spring and Spring Boot
---
---@brief [[
---Runs the Spring Boot language server in Spring Boot projects (and only there), for:
---
---  - application.properties and application.yml: completion of keys and values,
---    hover with the description, type, default and allowed values, checks of unknown
---    or deprecated keys
---  - @Value("${...}") completion and checks, SpEL, bean and endpoint symbols,
---    Boot hints and quick fixes in Java
---
---And on its own, from the project index, without waiting for any server:
---
---  - beans and endpoints pickers, usages of a property, an .http request for the
---    endpoint under the cursor, profiles, config files, actuator data of the running
---    app (health, metrics, env, beans, mappings, loggers...)
---  - hover docs with links for Spring, Spring Data, Spring Boot, Jakarta Persistence,
---    Hibernate, Bean Validation, Lombok, JUnit and Mockito annotations
---
---Actions (`:Java spring {action}`):
---  beans      Beans of the project                     <leader>jbb
---  endpoints  Request mappings                         <leader>jbe
---  usages     Where a property is used                 <leader>jbu
---  http       .http request, sent with kulala.nvim     <leader>jbh
---  profile    Set the active Spring profiles           <leader>jbp
---  config     Open an application config file          <leader>jbc
---  actuator   Data of the running app                  <leader>jba
---  symbols    Spring symbols from the server           <leader>jbs
---
---Options in `tools.spring`: `memory` ('1G'), `jvm_args`, `log_file`, `log_level`,
---`settings` (merged into the server settings), `jpql` (the server's own JPQL checks,
---off since the jpa tool does them).
---@brief ]]

local M = {
  desc = 'Spring Boot: properties, beans, endpoints, profiles, actuator, annotation docs',
  tools = { 'actuator', 'aop', 'cloud', 'http', 'initializr', 'modulith', 'openapi', 'security', 'thymeleaf' },
}

---Whether jdtls was given Spring's bundle when it started.
M.bundled = false

local function root()
  return require('java-tools.core.project').root_of(0)
end

local function actions()
  return require('java-tools.tools.spring.actions')
end

local FT = { 'java', 'jproperties', 'yaml', 'html' }

M.actions = {
  beans = {
    desc = 'Beans of the project',
    impl = function()
      actions().beans(root())
    end,
    ft = FT,
  },
  endpoints = {
    desc = 'Request mappings of the project',
    impl = function()
      actions().endpoints(root())
    end,
    ft = FT,
  },
  usages = {
    desc = 'Where the property under the cursor is used',
    impl = function(args)
      actions().usages(root(), args[1])
    end,
    ft = FT,
  },
  http = {
    desc = 'Write an .http request for the endpoint under the cursor',
    impl = function()
      actions().http(root())
    end,
  },
  profile = {
    desc = 'Set the active Spring profiles',
    impl = function(args)
      actions().profile(root(), args[1])
    end,
    complete = function()
      return actions().profiles(root())
    end,
    ft = FT,
  },
  config = {
    desc = 'Open an application config file',
    impl = function()
      actions().config(root())
    end,
    ft = FT,
  },
  actuator = {
    desc = 'Actuator data of the running app like health, metrics and env',
    impl = function(args)
      actions().actuator(root(), args[1])
    end,
    complete = function()
      return { 'health', 'metrics', 'env', 'beans', 'mappings', 'configprops', 'loggers', 'info', 'threaddump' }
    end,
    ft = FT,
  },
  wiring = {
    desc = 'Beans for the injection point here, or where this bean is injected',
    impl = function()
      require('java-tools.tools.spring.beans').navigate(root())
    end,
  },
  symbols = {
    desc = 'Spring symbols from the Spring Boot server',
    impl = function(args)
      actions().symbols(args[1])
    end,
    ft = FT,
  },
}

M.keys = {
  { 'bb', 'beans', ft = FT },
  { 'be', 'endpoints', ft = FT },
  { 'bu', 'usages', ft = FT },
  { 'bh', 'http' },
  { 'bp', 'profile', ft = FT },
  { 'bc', 'config', ft = FT },
  { 'ba', 'actuator', ft = FT },
  { 'bs', 'symbols', ft = FT },
  { 'bw', 'wiring' },
}

function M.bundles()
  local jars = require('java-tools.core.install').java_extensions('spring_boot')
  M.bundled = #jars > 0
  return jars
end

M.client_commands = {
  -- jdtls's Spring bundle asks for this once it has imported a Spring Boot project.
  ['vscode-spring-boot.ls.start'] = function()
    local server = require('java-tools.tools.spring.server')

    local function listen()
      server.execute('sts.vscode-spring-boot.enableClasspathListening', { true })
    end

    if server.client() then
      listen()
    else
      local group = vim.api.nvim_create_augroup('java-tools.spring.start', { clear = true })

      vim.api.nvim_create_autocmd('LspAttach', {
        group = group,
        callback = function(args)
          local c = vim.lsp.get_client_by_id(args.data.client_id)

          if c and c.name == server.NAME then
            vim.api.nvim_del_augroup_by_id(group)
            vim.defer_fn(listen, 200)
          end
        end,
      })
    end

    return vim.NIL
  end,
}

function M.setup()
  local group = vim.api.nvim_create_augroup('java-tools.spring', { clear = true })
  local started = false

  local function maybe_start(buf)
    if started then
      return
    end

    local path = vim.api.nvim_buf_get_name(buf)

    if path == '' or path:match('^%a+://') then
      return
    end

    local project = require('java-tools.core.project').of(path)

    if project.uses.spring_boot then
      started = true
      require('java-tools.tools.spring.server').enable()
    end
  end

  vim.api.nvim_create_autocmd('FileType', {
    group = group,
    pattern = { 'java', 'yaml', 'jproperties' },
    callback = function(args)
      maybe_start(args.buf)
    end,
  })

  -- The buffer that loaded the plugin already had its FileType event.
  for _, buf in ipairs(vim.api.nvim_list_bufs()) do
    if
      vim.api.nvim_buf_is_loaded(buf) and vim.list_contains({ 'java', 'yaml', 'jproperties' }, vim.bo[buf].filetype)
    then
      maybe_start(buf)
    end
  end
end

local function props()
  return require('java-tools.tools.spring.props')
end

---Whether a buffer's project is a Spring one, so plain Java projects pay nothing.
---@param ctx java-tools.server.Ctx
---@return boolean
local function spring(ctx)
  return ctx.filetype == 'java' and require('java-tools.core.project').get(ctx.root).uses.spring_boot == true
end

local function spel()
  return require('java-tools.tools.spring.spel')
end

---Joins the lists two providers return.
local function both(a, b)
  if not a then
    return b
  end

  return b and vim.list_extend(a, b) or a
end

M.server = {
  filetypes = { 'java', 'jproperties', 'yaml' },
  completion = function(ctx)
    if spring(ctx) then
      return require('java-tools.tools.spring.urls').completion(ctx) or spel().completion(ctx)
    end

    return props().completion(ctx)
  end,
  definition = function(ctx)
    if spring(ctx) then
      return require('java-tools.tools.spring.urls').definition(ctx)
    end

    return props().definition(ctx)
  end,
  diagnostics = function(ctx)
    if not spring(ctx) then
      return nil
    end

    local found = both(
      require('java-tools.tools.spring.beans').diagnostics(ctx),
      require('java-tools.tools.spring.urls').diagnostics(ctx)
    )

    return both(
      found and require('java-tools.java.lsputil').diagnostics(ctx.lines, found, 'spring'),
      spel().diagnostics(ctx)
    )
  end,
  code_actions = function(ctx, range)
    if spring(ctx) then
      return both(require('java-tools.tools.spring.beans').code_actions(ctx, range), spel().code_actions(ctx, range))
    end
  end,
  hover = function(ctx)
    if ctx.filetype ~= 'java' then
      local text = props().hover(ctx)
      local values = require('java-tools.tools.spring.values').hover(ctx, props().own(ctx))

      if not values then
        return text
      end

      return function(done)
        values(function(list)
          done(text and list and (text .. '\n\n' .. list) or text or list)
        end)
      end
    end

    local expression = spring(ctx) and spel().hover(ctx)

    if expression then
      return expression
    end

    -- Annotation docs, for any Java project.
    local line, col = ctx.line, ctx.col + 1
    local s, e = col, col

    while s > 1 and line:sub(s - 1, s - 1):match('[%w_]') do
      s = s - 1
    end

    while e <= #line and line:sub(e, e):match('[%w_]') do
      e = e + 1
    end

    if line:sub(s - 1, s - 1) ~= '@' then
      return nil
    end

    local file = require('java-tools.java.index').file(ctx.path)
    return require('java-tools.java.annotations').markdown(line:sub(s, e - 1), file and file.imports)
  end,
}

function M.health()
  local h = vim.health
  local path = require('java-tools.core.install').path('spring_boot')

  if path then
    h.ok('Spring Boot language server installed at ' .. path)
  else
    h.info('Spring Boot language server is installed the first time a Spring Boot project opens')
  end

  local c = require('java-tools.tools.spring.server').client()

  if c then
    h.ok('spring-boot running in ' .. (c.root_dir or '?'))
  end
end

return M
