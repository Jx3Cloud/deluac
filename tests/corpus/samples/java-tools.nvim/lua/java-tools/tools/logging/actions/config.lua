---@mod java-tools.tools.logging.actions.config the actions on logging config
---
---@brief [[
---Creating `logback-spring.xml` or `log4j2-spring.xml` (`logback.xml` and `log4j2.xml` outside
---Spring), making logging asynchronous or synchronous again, structured and JSON output, and
---switching Spring Boot to Log4j2. Each reads what the project has first and offers only what its
---versions support.
---@brief ]]

local build = require('java-tools.tools.logging.build')
local common = require('java-tools.tools.logging.actions.common')
local levels = require('java-tools.tools.logging.levels')
local util = require('java-tools.core.util')

local M = {}

---The config options of a project.
---@param root string
---@param facts java-tools.logging.Facts
---@param backend 'logback'|'log4j2'
---@return java-tools.logging.ConfigOpts
local function options(root, facts, backend)
  local correlation

  if facts.tracing and backend == 'log4j2' then
    correlation = '[%X{traceId},%X{spanId}]'
  elseif facts.tracing then
    local modern = facts.boot and (facts.boot > 3 or facts.boot == 3 and (facts.boot_minor or 0) >= 2)

    correlation = modern and '${LOG_CORRELATION_PATTERN:-}' or '[%X{traceId:-},%X{spanId:-}]'
  end

  return {
    app = vim.fs.basename(root),
    pkg = common.base_package(root),
    spring = facts.spring,
    keys = require('java-tools.tools.logging.mdc').pattern_keys(root),
    correlation = correlation,
  }
end

---Adds the Disruptor to the build when Log4j2's async loggers need it.
---@param facts java-tools.logging.Facts
---@param root string
local function add_disruptor(facts, root)
  if not facts.disruptor then
    build.apply(root, { add = { vim.deepcopy(build.DISRUPTOR) } }, function(ok)
      if ok then
        util.notify('Added com.lmax:disruptor, which async loggers run on')
      end
    end)
  end
end

---The path of the new config of a backend.
---@param root string
---@param facts java-tools.logging.Facts
---@param backend 'logback'|'log4j2'
---@return string
local function new_path(root, facts, backend)
  local name = backend .. (facts.spring and '-spring' or '') .. '.xml'

  return vim.fs.joinpath(common.resources(root), name)
end

---Creates a config of `backend`, asking for the mode first.
---@param backend 'logback'|'log4j2'
---@param args string[]
---@param json? boolean
function M.create(backend, args, json)
  local root = common.root()
  local facts = common.facts()
  local path = new_path(root, facts, backend)

  if util.exists(path) then
    util.warn(vim.fs.basename(path) .. ' already exists')
    vim.cmd.edit(vim.fn.fnameescape(path))
    return
  end

  local mode = common.mode(backend, args[1], facts.spring)

  if not mode then
    return
  end

  local opts = options(root, facts, backend)
  local text

  if backend == 'logback' then
    opts.json = json
    text = require('java-tools.tools.logging.config.logback').new(opts)
    text = mode == 'sync' and text
      or require('java-tools.tools.logging.config.logback_async').make_async(text, {
        profile = mode == 'prod' and 'prod' or nil,
      })
  else
    local log4j2 = require('java-tools.tools.logging.config.log4j2')

    text = log4j2.new(opts)
    text = mode == 'async' and log4j2.make_async(text) or text
  end

  common.create(path, text)

  if backend == 'log4j2' then
    if mode ~= 'sync' then
      add_disruptor(facts, root)
    end

    if mode == 'all' then
      M.write_selector(root, facts, true)
    end

    local note = 'Created %s. Exclude spring-boot-starter-logging and add spring-boot-starter-log4j2 to use it.'

    util.notify(note:format(vim.fs.basename(path)))
  else
    util.notify('Created ' .. vim.fs.basename(path))
  end
end

---The `log4j2.component.properties` file of the project.
---@param root string
---@return string
local function properties_path(root)
  return vim.fs.joinpath(common.resources(root), 'log4j2.component.properties')
end

---Sets or removes the context selector line of the all-async mode.
---@param root string
---@param facts java-tools.logging.Facts
---@param on boolean
---@return boolean changed
function M.write_selector(root, facts, on)
  local log4j2 = require('java-tools.tools.logging.config.log4j2')
  local key = log4j2.selector_key(require('java-tools.tools.logging.facts').modern_log4j2(facts))
  local path = properties_path(root)
  local old = util.file_text(path)
  local text = old or ''

  if on then
    text = levels.set_property(text, key, log4j2.SELECTOR)
  else
    local kept = vim.tbl_filter(function(line)
      return not (line:match('^%s*log4j2%.contextSelector%s*[=:]') or line:match('^%s*Log4jContextSelector%s*[=:]'))
    end, util.lines(text))

    text = table.concat(kept, '\n')

    if not text:find('%S') and old then
      vim.fn.delete(path)
      return true
    end
  end

  return old ~= text and common.update(path, text .. (text:sub(-1) == '\n' and '' or '\n'), old or '')
end

---The backend an action is about: the one named, else the one the project has.
---@param args string[]
---@param facts java-tools.logging.Facts
---@return 'logback'|'log4j2'|nil
local function backend_of(args, facts)
  return (args[1] == 'logback' or args[1] == 'log4j2') and args[1] or facts.backend
end

---Makes the logging of the project asynchronous.
---@param args string[] `logback` or `log4j2`, then a mode
function M.async(args)
  local root = common.root()
  local facts = common.facts()
  local backend = backend_of(args, facts)

  if not backend then
    util.warn('No Logback or Log4j2 in this project to make asynchronous')
    return
  end

  local path = common.config(root, backend)
  local mode = backend == 'log4j2' and (args[2] or 'async') or nil

  local log4j2 = require('java-tools.tools.logging.config.log4j2')

  if backend == 'log4j2' and mode == 'all' and path and log4j2.is_async(util.file_text(path) or '') then
    util.warn('The config has async loggers. :Java logging sync first, the two do not go together.')
    return
  end

  if backend == 'log4j2' and mode == 'all' then
    local changed = M.write_selector(root, facts, true)

    add_disruptor(facts, root)
    util.notify(changed and 'Every Log4j2 logger is asynchronous now' or 'Log4j2 is asynchronous already')
    return
  end

  if not path then
    util.warn(('No %s config. :Java logging %s creates one.'):format(backend, backend))
    return
  end

  local old = util.file_text(path) or ''
  local new, count

  if backend == 'logback' then
    local async = require('java-tools.tools.logging.config.logback_async')

    new, count = async.make_async(old, { profile = args[2] == 'prod' and 'prod' or nil })
  else
    new, count = log4j2.make_async(old)
  end

  if count == 0 then
    local done = backend == 'logback' and require('java-tools.tools.logging.config.logback_async').is_async(old)
      or backend == 'log4j2' and log4j2.is_async(old)

    util.notify(vim.fs.basename(path) .. (done and ' is asynchronous already' or ' has no appender a logger uses'))
    return
  end

  common.update(path, new, old)

  if backend == 'log4j2' then
    add_disruptor(facts, root)
  end

  util.notify(('%s: %d %s asynchronous'):format(vim.fs.basename(path), count, count == 1 and 'is' or 'are'))
end

---Makes the logging of the project synchronous again.
---@param args string[] `logback` or `log4j2`
function M.sync(args)
  local root = common.root()
  local facts = common.facts()
  local backend = backend_of(args, facts)

  if not backend then
    util.warn('No Logback or Log4j2 in this project')
    return
  end

  local path = common.config(root, backend)
  local old = path and util.file_text(path) or ''
  local new, count

  if backend == 'logback' then
    new, count = require('java-tools.tools.logging.config.logback_async').make_sync(old)
  else
    new, count = require('java-tools.tools.logging.config.log4j2').make_sync(old)

    if M.write_selector(root, facts, false) then
      count = count + 1
    end
  end

  if count == 0 then
    util.notify(path and (vim.fs.basename(path) .. ' is synchronous already') or ('No %s config'):format(backend))
    return
  end

  if path then
    common.update(path, new, old)
  end

  if backend == 'log4j2' and facts.disruptor then
    build.apply(root, { remove = { build.DISRUPTOR } })
  end

  util.notify('Logging is synchronous again')
end

---Turns on Spring Boot's structured logging, in the application config.
---@param args string[] The format, then `console`, `file` or `both`.
function M.structured(args)
  local root = common.root()
  local facts = common.facts()

  if not facts.spring then
    util.warn('Structured logging is a Spring Boot feature. :Java logging json adds a JSON encoder instead.')
    return
  elseif not facts.structured then
    util.warn(
      ('Structured logging needs Spring Boot 3.4 or later, this is %s. :Java logging json adds a JSON encoder.'):format(
        require('java-tools.core.project').get(root).spring_boot or 'an unknown version'
      )
    )
    return
  end

  local ui = require('java-tools.core.ui')
  local format = vim.list_contains({ 'ecs', 'logstash', 'gelf' }, args[1]) and args[1]
    or ui.pick_one({ 'ecs', 'logstash', 'gelf' }, 'Structured log format')

  if not format then
    return
  end

  local target = vim.list_contains({ 'console', 'file', 'both' }, args[2]) and args[2]
    or ui.pick_one({ 'console', 'file', 'both' }, 'Structured logging in')

  if not target then
    return
  end

  for _, name in ipairs { 'console', 'file' } do
    if target == name or target == 'both' then
      levels.write_key(root, 'logging.structured.format.' .. name, format)
    end
  end

  util.notify(('logging.structured.format.%s=%s'):format(target == 'both' and 'console and file' or target, format))

  if common.config(root, 'logback') or common.config(root, 'log4j2') then
    util.warn("Your logging config has its own appenders. The structured format applies where Boot's are included.")
  end
end

---Adds logstash-logback-encoder and a JSON console appender.
---@param args string[] The mode of a config that has to be made.
function M.json(args)
  local root = common.root()
  local facts = common.facts()

  if facts.structured then
    util.warn('Spring Boot has structured logging from 3.4. :Java logging structured turns it on.')
    return
  elseif facts.backend == 'log4j2' then
    util.warn('The JSON encoder is for Logback. Log4j2 has JsonTemplateLayout in log4j-layout-template-json.')
    return
  end

  local path = common.config(root, 'logback')

  build.apply(root, { add = { vim.tbl_extend('force', build.LOGSTASH, { latest = true }) } }, function(ok)
    if not ok then
      return
    end

    if not path then
      M.create('logback', args, true)
      return
    end

    local old = util.file_text(path) or ''
    local new, changed = require('java-tools.tools.logging.config.logback').add_json(old)

    util.notify(
      changed and common.update(path, new, old) and 'Added a JSON appender to ' .. vim.fs.basename(path)
        or 'Added logstash-logback-encoder'
    )
  end)
end

---Switches Spring Boot from Logback to Log4j2 in the build.
function M.switch()
  local facts = common.facts()

  if not facts.spring then
    util.warn('Switching the starter is for Spring Boot projects')
    return
  elseif facts.backend == 'log4j2' then
    util.warn('This project uses Log4j2 already')
    return
  end

  local prompt = 'Exclude spring-boot-starter-logging and add spring-boot-starter-log4j2?'

  if not require('java-tools.core.ui').confirm(prompt) then
    return
  end

  build.apply(common.root(), { add = { vim.deepcopy(build.LOG4J2_STARTER) }, swap_logging = true }, function(ok)
    util.notify(ok and 'Spring Boot logs through Log4j2 now. :Java logging log4j2 creates its config.' or 'Not changed')
  end)
end

return M
