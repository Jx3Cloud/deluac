---@mod java-tools.tools.logging.complete.data what logback files can say
---
---@brief [[
---The static tables behind logback completion: the children of each element, snippets,
---classes with a line of doc, levels and the pattern conversion words.
---@brief ]]

local M = {}

---Children each logback element accepts.
M.LOGBACK_CHILDREN = {
  [''] = { 'configuration' },
  configuration = {
    'appender',
    'logger',
    'root',
    'springProfile',
    'springProperty',
    'include',
    'property',
    'contextName',
    'timestamp',
    'conversionRule',
    'statusListener',
    'shutdownHook',
    'contextListener',
    'variable',
    'define',
    'import',
  },
  springProfile = { 'appender', 'logger', 'root', 'property', 'springProfile', 'include' },
  appender = {
    'encoder',
    'layout',
    'file',
    'append',
    'immediateFlush',
    'rollingPolicy',
    'triggeringPolicy',
    'filter',
    'target',
    'withJansi',
    'appender-ref',
    'queueSize',
    'discardingThreshold',
    'neverBlock',
    'prudent',
  },
  encoder = { 'pattern', 'charset', 'outputPatternAsHeader', 'layout', 'includeContext', 'providers', 'customFields' },
  layout = { 'pattern' },
  rollingPolicy = {
    'fileNamePattern',
    'maxHistory',
    'maxFileSize',
    'totalSizeCap',
    'cleanHistoryOnStart',
    'minIndex',
    'maxIndex',
  },
  triggeringPolicy = { 'maxFileSize' },
  filter = { 'level', 'onMatch', 'onMismatch', 'evaluator' },
  logger = { 'appender-ref', 'level' },
  root = { 'appender-ref', 'level' },
}

---Snippets for elements, where a bare tag is not enough.
M.SNIPPETS = {
  appender = '<appender name="${1:CONSOLE}" class="${2:ch.qos.logback.core.ConsoleAppender}">\n\t$0\n</appender>',
  logger = '<logger name="${1:com.example}" level="${2:DEBUG}"/>',
  root = '<root level="${1:INFO}">\n\t<appender-ref ref="${2:CONSOLE}"/>\n</root>',
  springProfile = '<springProfile name="${1:dev}">\n\t$0\n</springProfile>',
  springProperty = '<springProperty scope="context" name="${1:appName}" source="${2:spring.application.name}"/>',
  include = '<include resource="${1:org/springframework/boot/logging/logback/defaults.xml}"/>',
  property = '<property name="${1:LOG_FILE}" value="${2:logs/app.log}"/>',
  ['appender-ref'] = '<appender-ref ref="${1:CONSOLE}"/>',
  encoder = '<encoder>\n\t<pattern>${1:%d{yyyy-MM-dd HH:mm:ss.SSS} %-5level [%thread] %logger{36} - '
    .. '%msg%n}</pattern>\n</encoder>',
  rollingPolicy = '<rollingPolicy '
    .. 'class="${1:ch.qos.logback.core.rolling.SizeAndTimeBasedRollingPolicy}">\n\t<fileNamePattern>${2:logs/'
    .. 'app.%d{yyyy-MM-dd}.%i.log.gz}</fileNamePattern>\n\t<maxFileSize>${3:10MB}</'
    .. 'maxFileSize>\n\t<maxHistory>${4:30}</maxHistory>\n\t<totalSizeCap>${5:1GB}</totalSizeCap>\n</rollingPolicy>',
  filter = '<filter class="${1:ch.qos.logback.classic.filter.ThresholdFilter}">\n\t<level>${2:INFO}</level>\n</filter>',
}

---Classes by the element whose `class` attribute takes them.
M.CLASSES = {
  appender = {
    { 'ch.qos.logback.core.ConsoleAppender', 'Writes to System.out or System.err.' },
    { 'ch.qos.logback.core.FileAppender', 'Writes to one file.' },
    { 'ch.qos.logback.core.rolling.RollingFileAppender', 'Writes to a file and rolls it over by time or size.' },
    { 'ch.qos.logback.classic.AsyncAppender', 'Queues events and hands them to another appender on a worker thread.' },
    { 'ch.qos.logback.classic.net.SyslogAppender', 'Sends events to a syslog daemon.' },
    { 'ch.qos.logback.classic.net.SMTPAppender', 'Emails a buffer of events when an error happens.' },
    { 'ch.qos.logback.classic.db.DBAppender', 'Inserts events into database tables.' },
    { 'ch.qos.logback.classic.sift.SiftingAppender', 'Routes events to child appenders by an MDC key.' },
    { 'ch.qos.logback.core.read.ListAppender', 'Keeps events in a list, for tests.' },
    {
      'net.logstash.logback.appender.LogstashTcpSocketAppender',
      'logstash-logback-encoder: sends JSON events over TCP.',
    },
    {
      'io.opentelemetry.instrumentation.logback.appender.v1_0.OpenTelemetryAppender',
      'Sends events to OpenTelemetry logs.',
    },
  },
  encoder = {
    { 'ch.qos.logback.classic.encoder.PatternLayoutEncoder', 'Formats events with a <pattern>. The default.' },
    { 'ch.qos.logback.classic.encoder.JsonEncoder', 'Writes each event as a JSON object (logback 1.3.8+).' },
    { 'net.logstash.logback.encoder.LogstashEncoder', 'logstash-logback-encoder: Logstash JSON.' },
    {
      'net.logstash.logback.encoder.LoggingEventCompositeJsonEncoder',
      'logstash-logback-encoder: JSON built from providers.',
    },
    {
      'org.springframework.boot.logging.logback.StructuredLogEncoder',
      'Spring Boot structured logging (ecs, gelf, logstash).',
    },
  },
  layout = {
    { 'ch.qos.logback.classic.PatternLayout', 'Formats events with a pattern.' },
    { 'ch.qos.logback.classic.html.HTMLLayout', 'Formats events as an HTML table.' },
  },
  rollingPolicy = {
    {
      'ch.qos.logback.core.rolling.SizeAndTimeBasedRollingPolicy',
      'Rolls by date, and by size within a day. Needs %d and %i.',
    },
    { 'ch.qos.logback.core.rolling.TimeBasedRollingPolicy', 'Rolls by date in fileNamePattern.' },
    { 'ch.qos.logback.core.rolling.FixedWindowRollingPolicy', 'Renames files within an index window.' },
  },
  triggeringPolicy = {
    { 'ch.qos.logback.core.rolling.SizeBasedTriggeringPolicy', 'Rolls when the file reaches maxFileSize.' },
  },
  filter = {
    { 'ch.qos.logback.classic.filter.ThresholdFilter', 'Drops events below <level>.' },
    { 'ch.qos.logback.classic.filter.LevelFilter', 'Matches events of exactly <level>, then onMatch/onMismatch.' },
    { 'ch.qos.logback.core.filter.EvaluatorFilter', 'Matches events with an evaluator expression.' },
  },
}

M.LEVELS = { 'TRACE', 'DEBUG', 'INFO', 'WARN', 'ERROR', 'OFF', 'ALL' }
M.ON_MATCH = { 'ACCEPT', 'DENY', 'NEUTRAL' }

---Pattern conversion words with a line of doc. Logback first, Spring Boot after.
M.CONVERSIONS = {
  {
    'd',
    'Date of the event. %d{yyyy-MM-dd HH:mm:ss.SSS}, %d{ISO8601}, %d{HH:mm:ss}',
    '%d{${1:yyyy-MM-dd HH:mm:ss.SSS}}',
  },
  { 'date', 'Same as %d.', '%date{${1:ISO8601}}' },
  { 'thread', 'Name of the thread that logged.', '%thread' },
  { 't', 'Same as %thread.', '%t' },
  { 'level', 'Level of the event. Pad it with %-5level.', '%-5level' },
  { 'p', 'Same as %level.', '%-5p' },
  { 'le', 'Same as %level.', '%-5le' },
  { 'logger', 'Logger name. %logger{36} shortens package names to fit 36 characters.', '%logger{${1:36}}' },
  { 'c', 'Same as %logger.', '%c{${1:36}}' },
  { 'lo', 'Same as %logger.', '%lo{${1:36}}' },
  { 'msg', 'The message.', '%msg' },
  { 'm', 'Same as %msg.', '%m' },
  { 'message', 'Same as %msg.', '%message' },
  { 'n', 'Line separator of the platform.', '%n' },
  { 'X', 'MDC value. %X{traceId}, or %X for every key.', '%X{${1:traceId}}' },
  { 'mdc', 'Same as %X.', '%mdc{${1:key}}' },
  { 'ex', 'Stack trace of the exception. %ex{short}, %ex{full}, %ex{5}.', '%ex' },
  { 'exception', 'Same as %ex.', '%exception' },
  { 'xEx', 'Stack trace with packaging data (jar and version of each frame).', '%xEx' },
  { 'rEx', 'Stack trace with the root cause first.', '%rEx' },
  { 'nopex', 'No stack trace, and stops logback adding one.', '%nopex' },
  { 'C', 'Class of the caller. Slow: it builds a stack trace.', '%C{${1:1}}' },
  { 'class', 'Same as %C.', '%class' },
  { 'M', 'Method of the caller. Slow.', '%M' },
  { 'method', 'Same as %M.', '%method' },
  { 'L', 'Line number of the caller. Slow.', '%L' },
  { 'line', 'Same as %L.', '%line' },
  { 'F', 'File of the caller. Slow.', '%F' },
  { 'caller', 'Caller location as a stack frame. %caller{1}.', '%caller{${1:1}}' },
  { 'r', 'Milliseconds since the app started.', '%r' },
  { 'relative', 'Same as %r.', '%relative' },
  { 'contextName', 'Name of the logger context.', '%contextName' },
  { 'cn', 'Same as %contextName.', '%cn' },
  { 'marker', 'Marker of the event.', '%marker' },
  { 'property', 'Value of a context property or system property. %property{key}', '%property{${1:key}}' },
  {
    'replace',
    'Replaces text in a sub-pattern. %replace(%msg){"\\s", " "}',
    "%replace(${1:%msg}){'${2:regex}', '${3:with}'}",
  },
  { 'highlight', 'Colors the sub-pattern by level: red for ERROR, blue for INFO...', '%highlight(${1:%-5level})' },
  { 'red', 'Red text.', '%red(${1:text})' },
  { 'green', 'Green text.', '%green(${1:text})' },
  { 'yellow', 'Yellow text.', '%yellow(${1:text})' },
  { 'blue', 'Blue text.', '%blue(${1:text})' },
  { 'magenta', 'Magenta text.', '%magenta(${1:text})' },
  { 'cyan', 'Cyan text.', '%cyan(${1:text})' },
  { 'white', 'White text.', '%white(${1:text})' },
  { 'gray', 'Gray text.', '%gray(${1:text})' },
  { 'boldRed', 'Bold red text. Also boldGreen, boldYellow, boldBlue...', '%boldRed(${1:text})' },
  { 'clr', 'Spring Boot: color by level, or %clr(text){faint|red|green|yellow|blue|magenta|cyan}.', '%clr(${1:%5p})' },
  { 'wEx', 'Spring Boot: stack trace with extra blank lines around it.', '%wEx' },
  { 'wex', 'Spring Boot: same as %wEx.', '%wex' },
  { 'applicationName', 'Spring Boot: spring.application.name in brackets.', '%applicationName' },
  { 'correlationId', 'Spring Boot 3.2+: trace and span ids when tracing is on.', '%correlationId' },
  { 'prefix', 'Prefixes each part with its name: %prefix(%d %level).', '%prefix(${1:%d %level})' },
}

return M
