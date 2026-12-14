---@mod java-tools.tools.logging logging
---
---@brief [[
---Logging for Spring Boot and plain Java: configs, async logging, the MDC, and SLF4J checks.
---Everything reads the project's versions first, so only what Boot 2, 3 or 4, SLF4J 1.7 or 2,
---Logback 1.2 to 1.5 and Log4j2 can run is offered.
---
---Configs
---  `:Java logging logback`      create logback-spring.xml (logback.xml outside Spring), asking
---                               for synchronous or asynchronous logging first
---  `:Java logging log4j2`       the same for log4j2-spring.xml
---  `:Java logging async`        make logging asynchronous: Logback appenders get an
---                               `AsyncAppender` each, Log4j2 loggers become `AsyncLogger`
---  `:Java logging sync`         and back, giving the file the way it was
---  `:Java logging structured`   Spring Boot 3.4+: `logging.structured.format.*` as ecs,
---                               logstash or gelf
---  `:Java logging json`         before 3.4: logstash-logback-encoder and a JSON appender
---  `:Java logging switch`       Spring Boot from Logback to Log4j2 in the build
---  `:Java logging level`        set logging.level.<package> from a picker of your packages,
---                               in application.properties/yml and live on a running app
---
---MDC
---  `:Java logging filter`       a filter that puts a request id in the MDC and the response
---  `:Java logging decorator`    a TaskDecorator and executor that carry the MDC into @Async
---  `:Java logging wrapper`      `MdcWrapper` for Runnable, Callable and CompletableFuture
---
---In Java
---  `:Java logging logger`       a logger for the class (or Lombok's @Slf4j)
---  `:Java logging fix`          fix every logging problem of the file
---
---Checks and quick fixes in Java buffers: a message built with `+` or `String.format`, a
---`{}` count that does not match the arguments, an exception logged as its message, costly
---arguments at debug and trace (the fluent API from SLF4J 2, an `isDebugEnabled()` guard
---before), a logger that is not `private static final` or belongs to another class, a
---logging API next to SLF4J, and `System.out` and `printStackTrace`.
---
---In logback*.xml and log4j2*.xml, completion offers the elements that fit the open
---tag, appender, encoder, policy and filter classes, levels, logger names from your
---packages, pattern conversion words (%d, %-5level, %logger{36}, %clr, ...) and the MDC keys
---of the project inside `%X{...}`. In Java it offers them inside `MDC.get("...")`.
---Hover explains a conversion word or class.
---@brief ]]

local levels = require('java-tools.tools.logging.levels')
local util = require('java-tools.core.util')

local M = {
  desc = 'Async logging, MDC, SLF4J checks, and Logback and Log4j2 configs',
}

---@return string root
local function root()
  return require('java-tools.core.project').root_of(0)
end

local LEVELS = { 'TRACE', 'DEBUG', 'INFO', 'WARN', 'ERROR', 'OFF' }

local function set_level(args)
  local r = root()
  local async = require('java-tools.core.async')

  async.run(function()
    local ui = require('java-tools.core.ui')
    local name = args[1]

    if not name then
      local list = vim.list_extend({ 'root' }, require('java-tools.tools.logging.complete').packages(r))
      vim.list_extend(list, {
        'org.springframework',
        'org.springframework.web',
        'org.springframework.security',
        'org.hibernate.SQL',
        'org.hibernate.orm.jdbc.bind',
      })
      name = ui.pick_one(list, 'Logger')
    end

    if not name then
      return
    end

    local level = args[2] and args[2]:upper() or ui.pick_one(LEVELS, 'Level of ' .. name)

    if not level then
      return
    end

    local path = levels.write(r, name, level)

    if path then
      util.notify(('logging.level.%s=%s in %s'):format(name, level, vim.fs.basename(path)))
    end

    local port = require('java-tools.tools.spring.actuator.client').running_port()

    if port then
      require('java-tools.tools.spring.actuator.panel').set_level(port, name == 'root' and 'ROOT' or name, level)
    end
  end)
end

---An action that runs `module.fn` inside a coroutine, since most of them ask a question.
---@param module string
---@param fn string
---@param ... any Arguments before the user's.
---@return fun(args: string[])
local function run(module, fn, ...)
  local fixed = { ... }

  return function(args)
    local params = vim.list_extend(vim.list_slice(fixed), { args })

    require('java-tools.core.async').run(function()
      require('java-tools.tools.logging.actions.' .. module)[fn](unpack(params))
    end)
  end
end

local JAVA = { 'java' }

M.actions = {
  logback = {
    desc = 'Create logback-spring.xml, synchronous or asynchronous',
    impl = function(args)
      run('config', 'create', 'logback')(args)
    end,
    complete = function()
      return { 'sync', 'async', 'prod' }
    end,
  },
  log4j2 = {
    desc = 'Create log4j2-spring.xml, synchronous or asynchronous',
    impl = function(args)
      run('config', 'create', 'log4j2')(args)
    end,
    complete = function()
      return { 'sync', 'async', 'all' }
    end,
  },
  async = {
    desc = 'Make logging asynchronous: AsyncAppender or AsyncLogger',
    impl = run('config', 'async'),
  },
  sync = {
    desc = 'Make logging synchronous again',
    impl = run('config', 'sync'),
  },
  structured = {
    desc = 'Turn on structured logging (Spring Boot 3.4+): ecs, logstash or gelf',
    impl = run('config', 'structured'),
    complete = function()
      return { 'ecs', 'logstash', 'gelf' }
    end,
  },
  json = {
    desc = 'Log JSON with logstash-logback-encoder (before Spring Boot 3.4)',
    impl = run('config', 'json'),
  },
  switch = {
    desc = 'Switch Spring Boot from Logback to Log4j2',
    impl = run('config', 'switch'),
  },
  filter = {
    desc = 'Add a filter that puts a request id in the MDC',
    impl = run('java', 'filter'),
  },
  decorator = {
    desc = 'Add a TaskDecorator that carries the MDC into @Async',
    impl = run('java', 'decorator'),
  },
  wrapper = {
    desc = 'Add MdcWrapper for Runnable, Callable and CompletableFuture',
    impl = run('java', 'wrapper'),
  },
  logger = {
    desc = 'Add a logger to this class',
    ft = JAVA,
    impl = run('java', 'logger'),
  },
  fix = {
    desc = 'Fix the logging problems of this file',
    ft = JAVA,
    impl = run('java', 'fix'),
  },
  level = {
    desc = 'Set the log level of a package, in config and live',
    impl = set_level,
    complete = function()
      return LEVELS
    end,
  },
}

M.keys = {
  { 'Ll', 'level', ft = { 'java', 'jproperties', 'yaml', 'xml' } },
  { 'Lb', 'logback' },
  { 'L4', 'log4j2' },
  { 'La', 'async' },
  { 'Ls', 'sync' },
  { 'LS', 'structured' },
  { 'Lj', 'json' },
  { 'Lx', 'switch' },
  { 'Lm', 'filter' },
  { 'Lt', 'decorator' },
  { 'Lw', 'wrapper' },
  { 'Lg', 'logger' },
  { 'Lf', 'fix' },
}

M.server = {
  filetypes = { 'xml', 'java' },
  trigger_characters = { '%', '<', '"', '{' },
}

-- The server calls the provider for every xml and Java buffer; bail out before loading anything.
local function is_logging(ctx)
  local name = vim.fs.basename(ctx.path)
  return name:match('^logback.*%.xml$') or name:match('^log4j2.*%.xml$')
end

M.server.completion = function(ctx)
  if is_logging(ctx) then
    return require('java-tools.tools.logging.complete').completion(ctx)
  elseif ctx.filetype == 'java' and ctx.before:find('MDC', 1, true) then
    return require('java-tools.tools.logging.complete').java_completion(ctx)
  end
end

M.server.hover = function(ctx)
  if is_logging(ctx) then
    return require('java-tools.tools.logging.complete').hover(ctx)
  end
end

M.server.diagnostics = function(ctx)
  return require('java-tools.tools.logging.check').diagnostics(ctx)
end

M.server.code_actions = function(ctx, range)
  return require('java-tools.tools.logging.check').code_actions(ctx, range)
end

return M
