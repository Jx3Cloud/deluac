---@mod java-tools.tools.jdk.buildfile Java version in build files
---
---@brief [[
---Pure text edits that set the Java version a Maven or Gradle build compiles for.
---@brief ]]

local M = {}

---Sets the Java version in a pom.xml.
---
---Changes `<java.version>` (Spring Boot), `<maven.compiler.release>`, or
---`<maven.compiler.source>`/`<target>`, whichever the POM uses. With none,
---adds `<maven.compiler.release>` to `<properties>`, creating it when missing.
---@param text string
---@param version string like `21`
---@return string text, string what changed
function M.pom(text, version)
  local done = false
  local what

  local function set(tag)
    local pat = '(<' .. tag:gsub('%.', '%%.') .. '>)%s*[^<]-%s*(</' .. tag:gsub('%.', '%%.') .. '>)'
    local n
    text, n = text:gsub(pat, '%1' .. version .. '%2')

    if n > 0 then
      done = true
      what = what or tag
    end
  end

  set('java.version')

  if not done then
    set('maven.compiler.release')
  end

  if not done then
    set('maven.compiler.source')
    set('maven.compiler.target')
  end

  if done then
    return text, what
  end

  local indent = text:match('\n(%s+)<[%w]') or '    '

  if text:find('<properties>', 1, true) then
    local new = text:gsub('([ \t]*)<properties>', function(ws)
      return ws
        .. '<properties>\n'
        .. ws
        .. indent
        .. '<maven.compiler.release>'
        .. version
        .. '</maven.compiler.release>'
    end, 1)
    return new, 'maven.compiler.release'
  end

  -- No <properties>: add one before <dependencies>, <build>, or the end of <project>.
  local block = indent
    .. '<properties>\n'
    .. indent
    .. indent
    .. '<maven.compiler.release>'
    .. version
    .. '</maven.compiler.release>\n'
    .. indent
    .. '</properties>\n\n'

  for _, anchor in ipairs { '<dependencies>', '<build>', '</project>' } do
    local s = text:find('\n[ \t]*' .. anchor)

    if s then
      return text:sub(1, s) .. block .. text:sub(s + 1), 'maven.compiler.release'
    end
  end

  return text, 'nothing'
end

---Sets the Java version in a build.gradle or build.gradle.kts.
---
---Changes the toolchain `languageVersion`, or `sourceCompatibility` and
---`targetCompatibility`. With none, adds a toolchain block.
---@param text string
---@param version string
---@param kts boolean Kotlin DSL
---@return string text, string what changed
function M.gradle(text, version, kts)
  local total = 0
  local n

  text, n = text:gsub('(JavaLanguageVersion%.of%()%s*%d+%s*(%))', '%1' .. version .. '%2')
  total = total + n

  if total > 0 then
    return text, 'toolchain'
  end

  text, n = text:gsub('(%a+Compatibility%s*=%s*)JavaVersion%.VERSION_[%d_]+', '%1JavaVersion.VERSION_' .. version)
  total = total + n
  text, n = text:gsub('(%a+Compatibility%s*=%s*)([\'"])[%d.]+([\'"])', '%1%2' .. version .. '%3')
  total = total + n
  text, n = text:gsub('(%a+Compatibility%s*=%s*)(%d[%d.]*)', '%1' .. version)
  total = total + n

  if total > 0 then
    return text, 'compatibility'
  end

  -- The same block works in Groovy (Gradle 7+) and Kotlin DSL.
  local _ = kts
  local block = ('\njava {\n    toolchain {\n        languageVersion = JavaLanguageVersion.of(%s)\n    }\n}\n'):format(
    version
  )

  return (text:gsub('%s+$', '')) .. '\n' .. block, 'toolchain'
end

---Parses `sdk list java` into candidates. Pure.
---@param out string
---@return { vendor: string, version: string, id: string, major: integer, installed: boolean, current: boolean }[]
function M.parse_sdk_list(out)
  local list = {}
  local vendor = ''

  for line in out:gmatch('[^\n]+') do
    if line:find('|', 1, true) and not line:match('Identifier%s*$') then
      local cols = vim.split(line, '|', { plain = true })

      if #cols >= 4 then
        local v = vim.trim(cols[1])

        if v ~= '' then
          vendor = v
        end

        local use = vim.trim(cols[2])
        local id = vim.trim(cols[#cols])
        local version = vim.trim(cols[3])
        local status = #cols >= 6 and vim.trim(cols[5]) or ''
        local major = require('java-tools.core.version').java(version)

        if id ~= '' and major then
          table.insert(list, {
            vendor = vendor,
            version = version,
            id = id,
            major = major,
            installed = status:find('installed', 1, true) ~= nil or use == '*' or use == '>>>',
            current = use == '>>>',
          })
        end
      end
    end
  end

  return list
end

return M
