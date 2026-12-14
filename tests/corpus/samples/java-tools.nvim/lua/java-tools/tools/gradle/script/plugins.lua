---@mod java-tools.tools.gradle.script.plugins plugins of a build script
---
---@brief [[
---Reads the plugins applied in the `plugins {}` block, and writes a plugin and its
---buildscript classpath entry into a script.
---@brief ]]

local block = require('java-tools.tools.gradle.script.block')

local M = {}

---@class java-tools.gradle.Plugin
---@field id string|nil plugin id, nil for a catalog alias
---@field alias string|nil catalog accessor of `alias(libs.plugins.x.y)`
---@field version string|nil
---@field row integer 0-based
---@field s integer|nil 0-based byte column where the version text starts
---@field e integer|nil column after the version text

---Plugins applied in the `plugins {}` block of a build script.
---@param lines string[]
---@return java-tools.gradle.Plugin[]
function M.plugins(lines)
  local out = {}
  local open, close = block.block(lines, 'plugins')

  for i = (open or -1) + 2, (close or -1) + 1 do
    local line = lines[i]
    local alias = line:match('alias%(%s*([%a_][%w_]*%.plugins%.[%w%.%-_]+)%s*%)')
    local id = line:match('id%s*%(?%s*["\']([^"\']+)["\']')
    local kotlin = line:match('kotlin%s*%(%s*"([%w%-_]+)"%s*%)')

    id = id or (kotlin and 'org.jetbrains.kotlin.' .. kotlin)

    if id or alias then
      local plugin = { id = id, alias = alias, row = i - 1 }
      local s, version, e = line:match('version%s*%(?%s*["\']()([^"\']+)()["\']')

      if s then
        plugin.version, plugin.s, plugin.e = version, s - 1, e - 1
      end

      table.insert(out, plugin)
    end
  end

  return out
end

---The buildscript classpath entry for a dependency, unless the block already has it.
---@param lines string[]
---@param kotlin boolean
---@param notation string `group:artifact:version`
---@return java-tools.pom.Edit|nil
function M.classpath_edit(lines, kotlin, notation)
  local entry = require('java-tools.tools.gradle.build').dep_line(kotlin, 'classpath', notation, false)
  local b_open, b_close = block.block(lines, 'buildscript')

  if not b_open or not b_close then
    return {
      row = 0,
      del = 0,
      lines = {
        'buildscript {',
        '    repositories {',
        '        mavenCentral()',
        '    }',
        '    dependencies {',
        '        ' .. entry,
        '    }',
        '}',
        '',
      },
    }
  end

  local ga = notation:match('^([^:]+:[^:]+)')

  if table.concat(lines, '\n', b_open + 1, b_close + 1):find(ga, 1, true) then
    return nil
  end

  local d_open, d_close = block.block(lines, 'dependencies', b_open + 2, b_close)

  if d_open and d_close and d_close > d_open then
    return { row = d_close, del = 0, lines = { '        ' .. entry } }
  end

  return { row = b_close, del = 0, lines = { '    dependencies {', '        ' .. entry, '    }' } }
end

---Edits that apply a plugin in a build script, Groovy or Kotlin: its line in the
---`plugins {}` block and, when given, a buildscript classpath entry. A plugin the
---script already mentions is left alone.
---@param lines string[] the build script
---@param id string plugin id
---@param version string
---@param opts { kotlin: boolean, classpath?: string } `classpath` as `group:artifact:version`
---@return java-tools.pom.Edit[]|nil edits, string|nil why
function M.plugin_edits(lines, id, version, opts)
  local p_open, p_close = block.block(lines, 'plugins')

  if not p_open or not p_close then
    return nil, 'no plugins {} block in the build script'
  end

  local edits = {}
  local classpath = opts.classpath and M.classpath_edit(lines, opts.kotlin, opts.classpath)

  if classpath then
    table.insert(edits, classpath)
  end

  if not table.concat(lines, '\n'):find(id, 1, true) then
    local entry = opts.kotlin and ('id("%s") version "%s"'):format(id, version)
      or ("id '%s' version '%s'"):format(id, version)
    local indent = lines[p_open + 2] and lines[p_open + 2]:match('^(%s+)%S') or '    '

    table.insert(edits, { row = p_close, del = 0, lines = { indent .. entry } })
  end

  return edits
end

return M
