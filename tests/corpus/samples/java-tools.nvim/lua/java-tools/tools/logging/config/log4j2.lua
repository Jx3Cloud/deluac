---@mod java-tools.tools.logging.config.log4j2 log4j2-spring.xml and log4j2.xml
---
---@brief [[
---A new Log4j2 config, and the switch between synchronous and asynchronous loggers.
---
---Mixed async keeps the `Logger` and `Root` elements and renames them `AsyncLogger` and
---`AsyncRoot`, which is all a config has to say. All-async leaves the XML alone and sets
---the context selector in `log4j2.component.properties`: `log4j2.contextSelector` from
---Log4j 2.10, `Log4jContextSelector` before. Both run on the LMAX Disruptor, which no
---Log4j2 release bundles. Do not mix the two.
---
---`make_async` and `make_sync` give the text back unchanged when there is nothing to do,
---and `make_sync(make_async(text))` is `text`.
---@brief ]]

local M = {}

M.SELECTOR = 'org.apache.logging.log4j.core.async.AsyncLoggerContextSelector'

---@param o java-tools.logging.ConfigOpts
---@return string
local function pattern(o)
  local keys = {}

  for _, key in ipairs(o.keys) do
    keys[#keys + 1] = ('[%%X{%s}]'):format(key)
  end

  local parts = { '%d{yyyy-MM-dd HH:mm:ss.SSS} %-5level [%t]', table.concat(keys, ' '), o.correlation }

  parts[#parts + 1] = '%c{1.} - %msg%n'

  return table.concat(parts, ' ')
end

---The synchronous config.
---@param o java-tools.logging.ConfigOpts
---@return string
function M.new(o)
  local pkg = o.pkg or 'com.example'
  local lines = {
    '<?xml version="1.0" encoding="UTF-8"?>',
    '<Configuration status="WARN" monitorInterval="30">',
    '',
    '    <Properties>',
    '        <Property name="LOG_DIR">${sys:LOG_PATH:-logs}</Property>',
    ('        <Property name="APP">%s</Property>'):format(o.app),
    ('        <Property name="PATTERN">%s</Property>'):format(pattern(o)),
    '    </Properties>',
    '',
    '    <Appenders>',
    '        <Console name="CONSOLE" target="SYSTEM_OUT">',
    '            <PatternLayout pattern="%highlight{${PATTERN}}"/>',
    '        </Console>',
    '',
    '        <RollingFile name="FILE" fileName="${LOG_DIR}/${APP}.log"',
    '                     filePattern="${LOG_DIR}/${APP}.%d{yyyy-MM-dd}.%i.log.gz">',
    '            <PatternLayout pattern="${PATTERN}"/>',
    '            <Policies>',
    '                <TimeBasedTriggeringPolicy/>',
    '                <SizeBasedTriggeringPolicy size="10 MB"/>',
    '            </Policies>',
    '            <DefaultRolloverStrategy max="30"/>',
    '        </RollingFile>',
    '    </Appenders>',
    '',
    '    <Loggers>',
  }

  if o.spring then
    vim.list_extend(lines, {
      '        <SpringProfile name="dev | local | default">',
      ('            <Logger name="%s" level="debug"/>'):format(pkg),
      '        </SpringProfile>',
      '        <SpringProfile name="prod">',
      ('            <Logger name="%s" level="info"/>'):format(pkg),
      '        </SpringProfile>',
      '',
    })
  else
    vim.list_extend(lines, { ('        <Logger name="%s" level="debug"/>'):format(pkg), '' })
  end

  vim.list_extend(lines, {
    '        <Root level="info">',
    '            <AppenderRef ref="CONSOLE"/>',
    '            <AppenderRef ref="FILE"/>',
    '        </Root>',
    '    </Loggers>',
    '',
    '</Configuration>',
    '',
  })

  return table.concat(lines, '\n')
end

local PAIRS = { { 'Logger', 'AsyncLogger' }, { 'Root', 'AsyncRoot' } }

---@param text string
---@param from string
---@param to string
---@return string text, integer count
local function rename(text, from, to)
  local total = 0

  for _, open in ipairs { '<', '</' } do
    local n
    text, n = text:gsub(open .. from .. '([%s/>])', open .. to .. '%1')
    total = total + (open == '<' and n or 0)
  end

  return text, total
end

---The config with `Logger` and `Root` renamed `AsyncLogger` and `AsyncRoot`.
---@param text string
---@return string text, integer count Loggers changed.
function M.make_async(text)
  local count = 0

  for _, pair in ipairs(PAIRS) do
    local n
    text, n = rename(text, pair[1], pair[2])
    count = count + n
  end

  return text, count
end

---The config with `AsyncLogger` and `AsyncRoot` renamed back.
---@param text string
---@return string text, integer count
function M.make_sync(text)
  local count = 0

  for _, pair in ipairs(PAIRS) do
    local n
    text, n = rename(text, pair[2], pair[1])
    count = count + n
  end

  return text, count
end

---Whether the config has an async logger, or none that is not async.
---@param text string
---@return boolean
function M.is_async(text)
  return text:find('<AsyncRoot', 1, true) ~= nil or text:find('<AsyncLogger', 1, true) ~= nil
end

---The name of the context selector setting for a Log4j2 release.
---@param modern boolean Log4j2 2.10 or later.
---@return string
function M.selector_key(modern)
  return modern and 'log4j2.contextSelector' or 'Log4jContextSelector'
end

return M
