---@mod java-tools.tools.spring.cloud.gateway.catalog what a gateway route can use
---
---@brief [[
---The predicates and filters of Spring Cloud Gateway with an example of their
---arguments, and the usual `spring.config.import` values.
---@brief ]]

local M = {}

M.PREDICATES = {
  Path = { args = 'Path=/orders/**', doc = 'Matches the request path. Several patterns separated by commas.' },
  Method = { args = 'Method=GET,POST', doc = 'Matches the HTTP methods.' },
  Header = { args = 'Header=X-Request-Id, \\d+', doc = 'Matches a header, with an optional regex for its value.' },
  Host = { args = 'Host=**.example.org', doc = 'Matches the Host header against Ant patterns.' },
  Query = { args = 'Query=green', doc = 'Matches a query parameter, with an optional regex for its value.' },
  Cookie = { args = 'Cookie=session, ch.p', doc = 'Matches a cookie by name and value regex.' },
  After = { args = 'After=2026-01-20T17:42:47.789-07:00[America/Denver]', doc = 'Matches requests after a date-time.' },
  Before = {
    args = 'Before=2026-01-20T17:42:47.789-07:00[America/Denver]',
    doc = 'Matches requests before a date-time.',
  },
  Between = { args = 'Between=<from>, <to>', doc = 'Matches requests between two date-times.' },
  RemoteAddr = { args = 'RemoteAddr=192.168.1.1/24', doc = 'Matches the client address against CIDR ranges.' },
  Weight = { args = 'Weight=group1, 8', doc = 'Splits traffic between routes of a group by weight.' },
  XForwardedRemoteAddr = {
    args = 'XForwardedRemoteAddr=192.168.1.1/24',
    doc = 'Like RemoteAddr, from X-Forwarded-For.',
  },
}

M.FILTERS = {
  StripPrefix = { args = 'StripPrefix=1', doc = 'Removes that many leading path segments before forwarding.' },
  PrefixPath = { args = 'PrefixPath=/api', doc = 'Adds a prefix to the forwarded path.' },
  RewritePath = {
    args = 'RewritePath=/orders/?(?<segment>.*), /$\\{segment}',
    doc = 'Rewrites the path with a regex and a replacement.',
  },
  SetPath = { args = 'SetPath=/{segment}', doc = 'Sets the forwarded path from a template of the matched path.' },
  AddRequestHeader = { args = 'AddRequestHeader=X-Request-Red, blue', doc = 'Adds a header to the forwarded request.' },
  AddRequestParameter = { args = 'AddRequestParameter=red, blue', doc = 'Adds a query parameter.' },
  AddResponseHeader = { args = 'AddResponseHeader=X-Response-Red, blue', doc = 'Adds a header to the response.' },
  RemoveRequestHeader = { args = 'RemoveRequestHeader=X-Request-Foo', doc = 'Removes a request header.' },
  RemoveResponseHeader = { args = 'RemoveResponseHeader=X-Response-Foo', doc = 'Removes a response header.' },
  SetStatus = { args = 'SetStatus=401', doc = 'Sets the response status.' },
  RedirectTo = { args = 'RedirectTo=302, https://example.org', doc = 'Redirects with a status and a URL.' },
  CircuitBreaker = {
    args = 'CircuitBreaker=orders',
    doc = 'Wraps the route in a Resilience4j circuit breaker. Long form takes `name` and `fallbackUri`.',
  },
  Retry = { args = 'Retry=3', doc = 'Retries failed requests. Long form takes retries, statuses, methods, backoff.' },
  RequestRateLimiter = {
    args = 'RequestRateLimiter',
    doc = 'Rate limits with a RateLimiter bean, by default Redis: `redis-rate-limiter.replenishRate`, '
      .. '`redis-rate-limiter.burstCapacity`, `key-resolver: "#{@userKeyResolver}"`.',
  },
  RequestSize = { args = 'RequestSize=5MB', doc = 'Rejects requests larger than the size.' },
  DedupeResponseHeader = {
    args = 'DedupeResponseHeader=Access-Control-Allow-Origin',
    doc = 'Removes duplicate header values.',
  },
  PreserveHostHeader = { args = 'PreserveHostHeader', doc = 'Forwards the original Host header.' },
  SaveSession = { args = 'SaveSession', doc = 'Saves the WebSession before forwarding.' },
  TokenRelay = { args = 'TokenRelay', doc = 'Forwards the OAuth2 access token of the user.' },
  FallbackHeaders = { args = 'FallbackHeaders', doc = 'Adds circuit breaker failure details to a fallback request.' },
  MapRequestHeader = { args = 'MapRequestHeader=Blue, X-Request-Red', doc = 'Copies one request header into another.' },
  SecureHeaders = { args = 'SecureHeaders', doc = 'Adds the recommended security headers.' },
}

M.CONFIG_IMPORTS = {
  { 'optional:configserver:', 'Config Server at spring.cloud.config.uri, if it is up' },
  { 'configserver:http://localhost:8888', 'Config Server; startup fails when it is down' },
  { 'optional:configserver:http://localhost:8888', 'Config Server at this URL, if it is up' },
  { 'optional:file:.env[.properties]', 'A .env file next to the app, if there is one' },
  { 'optional:classpath:', 'A file on the classpath, if there is one' },
  { 'consul:', 'Consul key-value config' },
  { 'vault://', 'HashiCorp Vault secrets' },
  { 'kubernetes:', 'Kubernetes ConfigMaps and Secrets' },
}

return M
