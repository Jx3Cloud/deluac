---@mod java-tools.tools.logging.java.filter the request id filter
---
---@brief [[
---Source of a filter that gives every request an id in the MDC: the `X-Request-Id` header
---when it is a plain token, a new UUID when it is missing or has anything a log line should
---not carry. The id goes back in the response header, and the MDC key is always removed
---when the request ends.
---
---`OncePerRequestFilter` on the servlet stack, with `javax.servlet` for Spring Boot 2 and
---`jakarta.servlet` from 3. `WebFilter` on WebFlux, which also puts the id in the Reactor
---context, as the thread that logs is not always the one that took the request.
---@brief ]]

local blocks = require('java-tools.tools.generate.templates.lines')

local M = {}

---@class java-tools.logging.FilterOpts: java-tools.generate.Opts
---@field jakarta boolean
---@field key string MDC key.
---@field header string Request and response header.

---@param o java-tools.logging.FilterOpts
---@return string[]
local function constants(o)
  return {
    '',
    ('public static final String HEADER = "%s";'):format(o.header),
    '',
    ('public static final String MDC_KEY = "%s";'):format(o.key),
    '',
    'private static final Pattern VALID = Pattern.compile("[A-Za-z0-9._-]{1,64}");',
    '',
  }
end

---@return string[]
local function request_id()
  return {
    '',
    'private static String requestId(String incoming) {',
    '    if (incoming != null && VALID.matcher(incoming).matches()) {',
    '        return incoming;',
    '    }',
    '',
    '    return UUID.randomUUID().toString();',
    '}',
  }
end

---The servlet filter.
---@param o java-tools.logging.FilterOpts
---@return string[]
function M.servlet(o)
  local ns = o.jakarta and 'jakarta' or 'javax'
  local lines = blocks.header(o, {
    ns .. '.servlet.FilterChain',
    ns .. '.servlet.ServletException',
    ns .. '.servlet.http.HttpServletRequest',
    ns .. '.servlet.http.HttpServletResponse',
    'java.io.IOException',
    'java.util.UUID',
    'java.util.regex.Pattern',
    'org.slf4j.MDC',
    'org.springframework.core.Ordered',
    'org.springframework.core.annotation.Order',
    'org.springframework.stereotype.Component',
    'org.springframework.web.filter.OncePerRequestFilter',
  })

  vim.list_extend(lines, { '@Component', '@Order(Ordered.HIGHEST_PRECEDENCE)' })

  local inner = constants(o)

  vim.list_extend(inner, {
    '@Override',
    'protected void doFilterInternal(HttpServletRequest request, HttpServletResponse response, FilterChain chain)',
    '        throws ServletException, IOException {',
    '    String requestId = requestId(request.getHeader(HEADER));',
    '',
    '    MDC.put(MDC_KEY, requestId);',
    '    response.setHeader(HEADER, requestId);',
    '',
    '    try {',
    '        chain.doFilter(request, response);',
    '    } finally {',
    '        MDC.remove(MDC_KEY);',
    '    }',
    '}',
  })
  vim.list_extend(inner, request_id())

  return blocks.body(lines, 'public class ' .. o.cls .. ' extends OncePerRequestFilter', inner)
end

---The WebFlux filter.
---@param o java-tools.logging.FilterOpts
---@return string[]
function M.reactive(o)
  local lines = blocks.header(o, {
    'java.util.UUID',
    'java.util.regex.Pattern',
    'org.slf4j.MDC',
    'org.springframework.core.Ordered',
    'org.springframework.core.annotation.Order',
    'org.springframework.stereotype.Component',
    'org.springframework.web.server.ServerWebExchange',
    'org.springframework.web.server.WebFilter',
    'org.springframework.web.server.WebFilterChain',
    'reactor.core.publisher.Mono',
  })

  vim.list_extend(lines, { '@Component', '@Order(Ordered.HIGHEST_PRECEDENCE)' })

  local inner = constants(o)

  vim.list_extend(inner, {
    '@Override',
    'public Mono<Void> filter(ServerWebExchange exchange, WebFilterChain chain) {',
    '    String requestId = requestId(exchange.getRequest().getHeaders().getFirst(HEADER));',
    '',
    '    exchange.getResponse().getHeaders().set(HEADER, requestId);',
    '',
    '    return chain.filter(exchange)',
    '            .doOnSubscribe(subscription -> MDC.put(MDC_KEY, requestId))',
    '            .doFinally(signal -> MDC.remove(MDC_KEY))',
    '            .contextWrite(context -> context.put(MDC_KEY, requestId));',
    '}',
  })
  vim.list_extend(inner, request_id())

  return blocks.body(lines, 'public class ' .. o.cls .. ' implements WebFilter', inner)
end

return M
