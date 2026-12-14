---@mod java-tools.tools.maven.conflicts.compat compatibility findings
---
---@brief [[
---Cheap checks that need no build run: Spring Boot against the Java version, the
---compiler release against the JDKs installed, the Gradle wrapper against the Java
---version it runs with, and BOMs like Spring Cloud against the Spring Boot version.
---@brief ]]

local semver = require('java-tools.core.version')

local M = {}

---Findings that need no build run: Spring Boot vs Java, compiler release vs JDKs,
---Gradle wrapper vs Java.
---@param p java-tools.Project
---@return { message: string, needle: string, severity: integer }[] `needle` is text to anchor the diagnostic on
function M.compat(p)
  local out = {}
  local sev = vim.lsp.protocol.DiagnosticSeverity
  local java = semver.java(p.java_version)
  local boot = p.versions.boot

  if boot and java and boot >= 3 and java < 17 then
    table.insert(out, {
      message = ('Spring Boot %s needs Java 17 or newer, the project targets %d'):format(p.spring_boot, java),
      needle = p.java_version,
      severity = sev.Error,
    })
  end

  if java then
    local runtimes = require('java-tools.core.runtimes')
    local newest = runtimes.jdk()

    if newest and newest.major < java then
      table.insert(out, {
        message = (
          'The project targets Java %d but the newest JDK ' .. 'installed is %d. `:Java jdk` can install one.'
        ):format(java, newest.major),
        needle = p.java_version,
        severity = sev.Warning,
      })
    end
  end

  if p.build == 'gradle' then
    local gradle = p.gradle_version
    local jvm = require('java-tools.tools.gradle.jvm')
    local jdks = require('java-tools.core.runtimes').find()

    if gradle and #jdks > 0 then
      if not jvm.pick(p, jdks) then
        local need = jvm.GRADLE_FOR_JAVA[jdks[1].major] or jvm.GRADLE_FOR_JAVA[27]

        table.insert(out, {
          message = (
            'Gradle %s runs on none of the installed JDKs. Use Gradle %s or newer: ./gradlew wrapper '
            .. '--gradle-version %s'
          ):format(gradle, need, need),
          needle = 'gradle',
          severity = sev.Warning,
        })
      end

      if boot and boot >= 4 and semver.compare(gradle, '8.14') < 0 then
        table.insert(out, {
          message = ('Spring Boot %s needs Gradle 8.14 or newer, the wrapper is %s'):format(p.spring_boot, gradle),
          needle = p.spring_boot,
          severity = sev.Error,
        })
      end
    end
  end

  vim.list_extend(out, require('java-tools.tools.spring.initializr.boms').check(p))

  return out
end

---Compat findings as diagnostics in a build file, anchored on the first line that holds the needle.
---@param ctx java-tools.server.Ctx
---@param p java-tools.Project
---@return lsp.Diagnostic[]
function M.compat_diagnostics(ctx, p)
  local out = {}

  for _, f in ipairs(M.compat(p)) do
    for i, line in ipairs(ctx.lines) do
      local s, e = line:find(f.needle or '', 1, true)

      if s and f.needle and f.needle ~= '' then
        table.insert(out, {
          range = { start = { line = i - 1, character = s - 1 }, ['end'] = { line = i - 1, character = e } },
          severity = f.severity,
          source = 'java-tools',
          code = 'compatibility',
          message = f.message,
        })
        break
      end
    end
  end

  return out
end

return M
