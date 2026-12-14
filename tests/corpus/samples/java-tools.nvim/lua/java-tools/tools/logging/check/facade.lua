---@mod java-tools.tools.logging.check.facade logging APIs next to the facade
---
---@brief [[
---A hint on an import of Log4j2's `Logger` or `LogManager`, `java.util.logging.Logger`, Logback's
---`Logger` or commons-logging's `Log` and `LogFactory`, in a project that has SLF4J. Code that
---logs through SLF4J works on any backend, and the backend is the one thing the config
---chooses. Code that configures a backend, Logback's `LoggerContext` for one, is no
---logging call and is not flagged.
---@brief ]]

local analysis = require('java-tools.tools.concurrency.analysis')

local M = {}

local DIRECT = {
  ['org.apache.logging.log4j.Logger'] = 'Log4j2',
  ['org.apache.logging.log4j.LogManager'] = 'Log4j2',
  ['java.util.logging.Logger'] = 'java.util.logging',
  ['ch.qos.logback.classic.Logger'] = 'Logback',
  ['org.apache.commons.logging.Log'] = 'commons-logging',
  ['org.apache.commons.logging.LogFactory'] = 'commons-logging',
}

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if
    not f.facts.has_slf4j
    or not (f.text:find('log4j', 1, true) or f.text:find('logging', 1, true) or f.text:find('logback', 1, true))
  then
    return out
  end

  for k, t in ipairs(f.toks) do
    if t.t == 'op' and t.v == '{' then
      break
    end

    if t.t == 'ident' and t.v == 'import' and not f:is(k + 1, 'static') then
      local last = k + 1

      while f.toks[last + 1] and not f:is(last + 1, ';') do
        last = last + 1
      end

      local name = f:slice(k + 1, last):gsub('%s', '')
      local backend = DIRECT[name]

      if backend then
        local message = '%s is used directly. Log through SLF4J, so the backend stays a config choice.'

        out[#out + 1] = f:problem(k + 1, last, analysis.HINT, 'logging.facade', message:format(backend))
      end
    end
  end

  return out
end

return M
