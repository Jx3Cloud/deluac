---@mod java-tools.tools.spring.security.api API use in a security configuration
---
---@brief [[
---Calls the Spring Security reference marks as deprecated or removed, CSRF turned off,
---and role names that make hasRole() fail at startup.
---
---Each API is judged by the project's Spring Security version, like 6.3: an error from
---the version that removed it, a warning from the one that deprecated it, nothing
---before that, and only a hint when the version is unknown.
---
---  WebSecurityConfigurerAdapter: deprecated 5.7, removed 6.0
---  antMatchers, mvcMatchers, regexMatchers: deprecated 5.8, removed 6.0
---  authorizeRequests, and(), configurers without a Customizer: deprecated 6.1, removed 7.0
---  AntPathRequestMatcher, MvcRequestMatcher: deprecated 6.5, removed 7.0
---  https://docs.spring.io/spring-security/reference/7.0/whats-new.html
---  @EnableGlobalMethodSecurity: deprecated 5.8 for @EnableMethodSecurity
---  https://docs.spring.io/spring-security/reference/servlet/authorization/method-security.html
---  When CSRF can be off:
---  https://docs.spring.io/spring-security/reference/features/exploits/csrf.html#csrf-when
---@brief ]]

local rules = require('java-tools.tools.spring.security.rules')

local M = {}

local ERROR, WARN, INFO = 1, 2, 3
local DEPRECATED = 2

-- Configurers of HttpSecurity that take a Customizer since 6.1.
local CONFIGURERS = {
  authorizeHttpRequests = true,
  cors = true,
  csrf = true,
  exceptionHandling = true,
  formLogin = true,
  frameOptions = true,
  headers = true,
  httpBasic = true,
  jwt = true,
  logout = true,
  oauth2Login = true,
  oauth2ResourceServer = true,
  rememberMe = true,
  requiresChannel = true,
  sessionManagement = true,
}

local RENAMED_MATCHERS = { antMatchers = true, mvcMatchers = true }

-- Request matcher classes PathPatternRequestMatcher replaced in 7.0.
local OLD_MATCHER_CLASSES = { AntPathRequestMatcher = true, MvcRequestMatcher = true }

---Severity and the first sentence for an API, by the project's Spring Security version:
---an error from the version that removed it, a warning from the one that deprecated it,
---nothing before that, and a hint when the version is unknown.
---@param current string|nil like `6.3`
---@param name string
---@param deprecated string version that deprecated it
---@param removed? string version that removed it
---@return integer|nil severity, string sentence
local function lifecycle(current, name, deprecated, removed)
  local compare = require('java-tools.core.version').compare

  if current and removed and compare(current, removed) >= 0 then
    return ERROR, ('%s was removed in Spring Security %s.'):format(name, removed)
  end

  local later = removed and (', and Spring Security %s removes it'):format(removed) or ''

  if not current then
    return INFO, ('%s is deprecated from Spring Security %s%s.'):format(name, deprecated, later)
  end

  if compare(current, deprecated) >= 0 then
    return WARN, ('%s is deprecated since Spring Security %s%s.'):format(name, deprecated, later)
  end

  return nil, ''
end

---@param toks java-tools.java.Token[]
---@param i integer
---@param ... string
local function at(toks, i, ...)
  for k, v in ipairs { ... } do
    local t = toks[i + k - 1]

    if not t or t.v ~= v then
      return false
    end
  end

  return true
end

---An edit that renames the token.
---@param t java-tools.java.Token
---@param name string
local function rename(t, name)
  return { s = t.s, e = t.e + 1, text = name }
end

---Whether a file configures HttpSecurity or ServerHttpSecurity.
---@param text string
local function configures_http(text)
  return text:find('HttpSecurity', 1, true) ~= nil
end

---Whether an authorizeRequests block passes a string to access(), which
---authorizeHttpRequests doesn't take.
---@param blocks java-tools.security.Block[]
---@param call java-tools.java.Token
local function uses_string_access(blocks, call)
  for _, block in ipairs(blocks) do
    if block.call == call then
      for _, rule in ipairs(block.rules) do
        if rule.access and rule.access.v == 'access' and #rule.access_args > 0 then
          return true
        end
      end
    end
  end

  return false
end

---Whether the configurer call at i turns it off: csrf(AbstractHttpConfigurer::disable),
---csrf(csrf -> csrf.disable()) or csrf().disable().
---@param toks java-tools.java.Token[]
---@param i integer
local function disabled(toks, i)
  local close = rules.close(toks, i + 1)

  if not close then
    return false
  end

  for k = i + 2, close - 1 do
    if toks[k].v == 'disable' then
      return true
    end
  end

  return close == i + 2 and at(toks, close + 1, '.', 'disable')
end

-- Logins that leave a session cookie in the browser.
local BROWSER_LOGINS = { formLogin = true, oauth2Login = true, rememberMe = true, saml2Login = true }

---How CSRF being off reads in this file, or nil when it's off for a stateless API.
---@param text string
---@param toks java-tools.java.Token[]
---@return integer|nil severity, string|nil message
local function csrf_verdict(text, toks)
  for i, t in ipairs(toks) do
    if t.t == 'ident' and BROWSER_LOGINS[t.v] and at(toks, i + 1, '(') and not disabled(toks, i) then
      return WARN,
        (
          'CSRF protection is off, but %s() logs users in through the browser, so the session cookie goes with '
          .. 'every request and a forged form on another site can act as them. Turn it off only for stateless APIs '
          .. 'that take a token in a header.'
        ):format(t.v)
    end
  end

  if text:find('STATELESS', 1, true) or text:find('oauth2ResourceServer', 1, true) then
    return nil
  end

  return INFO,
    'CSRF protection is off. That is fine for a stateless API that takes a token in a header, like a JWT. If browsers '
      .. 'log in with a session cookie, keep it on.'
end

---Problems with the API a file uses.
---@param text string
---@param toks java-tools.java.Token[]
---@param current? string Spring Security version of the project, like `6.3`.
---@return java-tools.security.Problem[]
function M.check(text, toks, current)
  local out = {}
  local http = configures_http(text)
  local blocks

  local function push(p)
    out[#out + 1] = p
  end

  ---A deprecated API: severity and message by when it goes away.
  local function old(p, name, deprecated, removed, advice)
    local severity, sentence = lifecycle(current, name, deprecated, removed)

    if not severity then
      return
    end
    p.severity, p.message, p.tags, p.code = severity, sentence .. ' ' .. advice, { DEPRECATED }, 'security.deprecated'
    push(p)
  end

  for i, t in ipairs(toks) do
    local dot_call = t.t == 'ident' and toks[i - 1] and toks[i - 1].v == '.' and at(toks, i + 1, '(')

    if t.v == 'authorizeRequests' and at(toks, i + 1, '(') then
      blocks = blocks or rules.find(text, toks)
      old(
        {
          s = t.s,
          e = t.e,
          fix = not uses_string_access(blocks, t)
              and { title = 'Use authorizeHttpRequests', edits = { rename(t, 'authorizeHttpRequests') } }
            or nil,
        },
        'authorizeRequests()',
        '6.1',
        '7.0',
        'Use authorizeHttpRequests(), which checks every request, error and forward dispatches included.'
      )
    elseif dot_call and RENAMED_MATCHERS[t.v] then
      old({
        s = t.s,
        e = t.e,
        -- requestMatchers() only exists from 5.8 on.
        fix = (not current or require('java-tools.core.version').compare(current, '5.8') >= 0)
            and { title = 'Use requestMatchers', edits = { rename(t, 'requestMatchers') } }
          or nil,
      }, t.v .. '()', '5.8', '6.0', 'Use requestMatchers(), which picks the matcher for you.')
    elseif dot_call and t.v == 'regexMatchers' then
      old(
        { s = t.s, e = t.e },
        'regexMatchers()',
        '5.8',
        '6.0',
        'Use requestMatchers(RegexRequestMatcher.regexMatcher("...")).'
      )
    elseif t.v == 'WebSecurityConfigurerAdapter' and toks[i - 1] and toks[i - 1].v == 'extends' then
      old(
        { s = t.s, e = t.e },
        'WebSecurityConfigurerAdapter',
        '5.7',
        '6.0',
        'Declare a SecurityFilterChain @Bean that takes HttpSecurity instead.'
      )
    elseif OLD_MATCHER_CLASSES[t.v] and toks[i - 1] and toks[i - 1].v ~= '.' and toks[i - 1].v ~= 'import' then
      old(
        { s = t.s, e = t.e },
        t.v,
        '6.5',
        '7.0',
        'Use PathPatternRequestMatcher, or pass the pattern to requestMatchers().'
      )
    elseif t.v == 'EnableGlobalMethodSecurity' and toks[i - 1] and toks[i - 1].v == '@' then
      local edits = {}

      for _, x in ipairs(toks) do
        if x.t == 'ident' and x.v == 'EnableGlobalMethodSecurity' then
          edits[#edits + 1] = rename(x, 'EnableMethodSecurity')
        end
      end

      old(
        { s = toks[i - 1].s, e = t.e, fix = { title = 'Use @EnableMethodSecurity', edits = edits } },
        '@EnableGlobalMethodSecurity',
        '5.8',
        nil,
        'Use @EnableMethodSecurity, which turns on @PreAuthorize and @PostAuthorize by default.'
      )
    elseif http and dot_call and t.v == 'and' and at(toks, i + 1, '(', ')') then
      old(
        { s = t.s, e = toks[i + 2].e },
        'and()',
        '6.1',
        '7.0',
        'Give each configurer a lambda, like http.csrf(csrf -> ...), and no and() is needed.'
      )
    elseif http and dot_call and CONFIGURERS[t.v] and at(toks, i + 1, '(', ')') then
      local fix

      if at(toks, i + 3, '.', 'disable', '(', ')') then
        local lambda = ('%s(%s -> %s.disable())'):format(t.v, t.v, t.v)

        fix = {
          title = 'Use ' .. lambda,
          edits = { { s = t.s, e = toks[i + 6].e + 1, text = lambda } },
        }
      end

      old(
        { s = t.s, e = toks[i + 2].e, fix = fix },
        t.v .. '() without a Customizer',
        '6.1',
        '7.0',
        ('Pass one, like %s(Customizer.withDefaults()) or %s(c -> ...).'):format(t.v, t.v)
      )
    end

    if http and t.v == 'csrf' and at(toks, i + 1, '(') and disabled(toks, i) then
      local severity, message = csrf_verdict(text, toks)

      if severity then
        push { s = t.s, e = t.e, severity = severity, code = 'security.csrf-disabled', message = message }
      end
    end

    if dot_call and (t.v == 'hasRole' or t.v == 'hasAnyRole') then
      local close = rules.close(toks, i + 1) or i

      for k = i + 2, close - 1 do
        local arg = toks[k]
        local bare = arg.t == 'string' and arg.v:match('^ROLE_(.+)$')

        if bare then
          push {
            s = arg.s,
            e = arg.e,
            severity = ERROR,
            code = 'security.role-prefix',
            message = (
              '%s() adds ROLE_ itself and rejects a role that already has it, so the app fails to start. Write '
              .. "'%s', or use hasAuthority('%s')."
            ):format(t.v, bare, arg.v),
            fix = { title = ("Change to '%s'"):format(bare), edits = { { s = arg.vs, e = arg.vs + 5, text = '' } } },
          }
        end
      end
    end
  end

  return out
end

return M
