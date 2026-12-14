---@mod java-tools.tools.logging.config.logback logback-spring.xml and logback.xml
---
---@brief [[
---A new Logback config: console, a rolling file and per-profile levels for Spring Boot, or the
---same without the Spring parts for a plain project. Every pattern carries the MDC keys
---of the project, `[%X{requestId:-}]`, and the trace and span ids when a tracer is on.
---
---The text is the synchronous config. Making it asynchronous is `logback_async`, so a new
---file and an existing one convert the same way.
---@brief ]]

local M = {}

---@class java-tools.logging.ConfigOpts
---@field app string Application name, the log file's name.
---@field pkg? string Base package, for its own log level.
---@field spring boolean A Spring Boot project: `logback-spring.xml` with profiles.
---@field keys string[] MDC keys that go in the pattern.
---@field correlation? string Pattern of the trace and span ids, when a tracer fills the MDC.
---@field json? boolean A JSON console appender for production.

---`[%X{a:-}] [%X{b:-}]` for the keys.
---@param keys string[]
---@param wrap? fun(s: string): string
---@return string
local function mdc(keys, wrap)
  local parts = {}

  for _, key in ipairs(keys) do
    local part = ('[%%X{%s:-}]'):format(key)

    parts[#parts + 1] = wrap and wrap(part) or part
  end

  return table.concat(parts, ' ')
end

---The pattern of the file and of a plain project's console.
---@param o java-tools.logging.ConfigOpts
---@return string
local function file_pattern(o)
  local parts = { '%d{yyyy-MM-dd HH:mm:ss.SSS} %-5level [%thread]', mdc(o.keys) }

  parts[#parts + 1] = o.correlation
  parts[#parts + 1] = '%logger{36} - %msg%n'

  return table.concat(parts, ' ')
end

---@param o java-tools.logging.ConfigOpts
---@return string
local function console_pattern(o)
  local parts = {
    '%d{HH:mm:ss.SSS} %clr(%-5level) %clr([%thread]){faint}',
    mdc(o.keys, function(s)
      return ('%%clr(%s){faint}'):format(s)
    end),
  }

  parts[#parts + 1] = o.correlation
  parts[#parts + 1] = '%clr(%logger{36}){cyan} - %msg%n%wEx'

  return table.concat(parts, ' ')
end

---@param o java-tools.logging.ConfigOpts
---@return string[]
local function head(o)
  local lines = { '<?xml version="1.0" encoding="UTF-8"?>', '<configuration scan="true" scanPeriod="30 seconds">', '' }

  if o.spring then
    vim.list_extend(lines, {
      '    <include resource="org/springframework/boot/logging/logback/defaults.xml"/>',
      '',
      '    <springProperty scope="context" name="appName" source="spring.application.name"'
        .. (' defaultValue="%s"/>'):format(o.app),
      '    <property name="LOG_DIR" value="${LOG_PATH:-logs}"/>',
      ('    <property name="CONSOLE_PATTERN" value="%s"/>'):format(console_pattern(o)),
    })
  else
    vim.list_extend(lines, {
      ('    <property name="appName" value="%s"/>'):format(o.app),
      '    <property name="LOG_DIR" value="${LOG_PATH:-logs}"/>',
    })
  end

  table.insert(lines, ('    <property name="FILE_PATTERN" value="%s"/>'):format(file_pattern(o)))

  return lines
end

---@param o java-tools.logging.ConfigOpts
---@return string[]
local function appenders(o)
  local console = o.spring and '${CONSOLE_PATTERN}' or '${FILE_PATTERN}'
  local lines = {
    '',
    '    <appender name="CONSOLE" class="ch.qos.logback.core.ConsoleAppender">',
    '        <encoder>',
    '            <pattern>' .. console .. '</pattern>',
    '            <charset>UTF-8</charset>',
    '        </encoder>',
    '    </appender>',
  }

  if o.json then
    vim.list_extend(lines, {
      '',
      '    <appender name="JSON" class="ch.qos.logback.core.ConsoleAppender">',
      '        <encoder class="net.logstash.logback.encoder.LogstashEncoder"/>',
      '    </appender>',
    })
  end

  vim.list_extend(lines, {
    '',
    '    <appender name="FILE" class="ch.qos.logback.core.rolling.RollingFileAppender">',
    '        <file>${LOG_DIR}/${appName}.log</file>',
    '        <encoder>',
    '            <pattern>${FILE_PATTERN}</pattern>',
    '            <charset>UTF-8</charset>',
    '        </encoder>',
    '        <rollingPolicy class="ch.qos.logback.core.rolling.SizeAndTimeBasedRollingPolicy">',
    '            <fileNamePattern>${LOG_DIR}/${appName}.%d{yyyy-MM-dd}.%i.log.gz</fileNamePattern>',
    '            <maxFileSize>10MB</maxFileSize>',
    '            <maxHistory>30</maxHistory>',
    '            <totalSizeCap>1GB</totalSizeCap>',
    '        </rollingPolicy>',
    '    </appender>',
    '',
  })

  return lines
end

---@param o java-tools.logging.ConfigOpts
---@param pkg string
---@return string[]
local function loggers(o, pkg)
  if not o.spring then
    return {
      ('    <logger name="%s" level="DEBUG"/>'):format(pkg),
      '',
      '    <root level="INFO">',
      '        <appender-ref ref="CONSOLE"/>',
      '        <appender-ref ref="FILE"/>',
      '    </root>',
    }
  end

  return {
    '    <springProfile name="dev | local | default">',
    ('        <logger name="%s" level="DEBUG"/>'):format(pkg),
    '        <root level="INFO">',
    '            <appender-ref ref="CONSOLE"/>',
    '        </root>',
    '    </springProfile>',
    '',
    '    <springProfile name="test">',
    '        <root level="WARN">',
    '            <appender-ref ref="CONSOLE"/>',
    '        </root>',
    '    </springProfile>',
    '',
    '    <springProfile name="prod">',
    ('        <logger name="%s" level="INFO"/>'):format(pkg),
    '        <root level="WARN">',
    ('            <appender-ref ref="%s"/>'):format(o.json and 'JSON' or 'CONSOLE'),
    '            <appender-ref ref="FILE"/>',
    '        </root>',
    '    </springProfile>',
  }
end

---The synchronous config.
---@param o java-tools.logging.ConfigOpts
---@return string
function M.new(o)
  local lines = head(o)

  vim.list_extend(lines, appenders(o))
  vim.list_extend(lines, loggers(o, o.pkg or 'com.example'))
  vim.list_extend(lines, { '', '</configuration>', '' })

  return table.concat(lines, '\n')
end

---The config with a JSON console appender, and production logging to it instead of the
---plain console. Nothing changes when it has one already.
---@param text string
---@return string text, boolean changed
function M.add_json(text)
  if text:find('LogstashEncoder', 1, true) then
    return text, false
  end

  local lines = vim.split(text, '\n', { plain = true })
  local last

  for i, line in ipairs(lines) do
    last = line:find('</appender>', 1, true) and i or last
  end

  if not last then
    return text, false
  end

  local indent = lines[last]:match('^(%s*)')
  local unit = (lines[last - 1] or ''):match('^(%s*)'):sub(#indent + 1)
  local rows = {
    '',
    ('%s<appender name="JSON" class="ch.qos.logback.core.ConsoleAppender">'):format(indent),
    ('%s%s<encoder class="net.logstash.logback.encoder.LogstashEncoder"/>'):format(indent, unit),
    indent .. '</appender>',
  }

  for k, row in ipairs(rows) do
    table.insert(lines, last + k, row)
  end

  local in_prod = false

  for i, line in ipairs(lines) do
    if line:match('<springProfile[^>]-name="[^"]*prod[^"]*"') then
      in_prod = true
    elseif line:find('</springProfile>', 1, true) then
      in_prod = false
    end

    if in_prod and line:find('ref="CONSOLE"', 1, true) then
      lines[i] = line:gsub('ref="CONSOLE"', 'ref="JSON"')
    end
  end

  return table.concat(lines, '\n'), true
end

return M
