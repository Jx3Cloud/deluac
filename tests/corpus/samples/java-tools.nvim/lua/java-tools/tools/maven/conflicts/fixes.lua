---@mod java-tools.tools.maven.conflicts.fixes conflict fixes
---
---@brief [[
---Edits that make a build use one version of an artifact: a pin in
---<dependencyManagement>, an <exclusion>, a Gradle constraint or a forced version.
---Also the commands the code actions run.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---Lines of a <dependencyManagement> entry and the edit that adds it to a pom.
---@param text string
---@param g string
---@param a string
---@param v string
---@return java-tools.pom.Edit|nil
function M.pom_pin(text, g, a, v)
  local pom = require('java-tools.tools.maven.pom')
  local info = pom.read(text)

  if not info.project then
    return nil
  end

  local unit = pom.indent_unit(text)
  local dm = pom.child(info.project, 'dependencyManagement')
  local dmdeps = dm and pom.child(dm, 'dependencies')

  for _, d in ipairs(info.deps) do
    if d.managed and d.g == g and d.a == a then
      return pom.set_version(text, d, v)
    end
  end

  if dmdeps and dmdeps.close_s then
    local row = util.offset_to_pos(text, dmdeps.close_s)
    local indent = (vim.split(text, '\n', { plain = true })[row + 1] or ''):match('^%s*') .. unit
    return { row = row, del = 0, lines = pom.dependency_lines({ g = g, a = a, v = v }, indent, unit) }
  end

  -- New block before <dependencies>.
  local anchor = pom.child(info.project, 'dependencies') or pom.child(info.project, 'build')
  local row = anchor and util.offset_to_pos(text, anchor.open_s) or util.offset_to_pos(text, info.project.close_s)
  local base = unit
  local lines = { base .. '<dependencyManagement>', base .. unit .. '<dependencies>' }
  vim.list_extend(lines, pom.dependency_lines({ g = g, a = a, v = v }, base .. unit .. unit, unit))
  vim.list_extend(lines, { base .. unit .. '</dependencies>', base .. '</dependencyManagement>' })

  return { row = row, del = 0, lines = lines }
end

---Edit that adds an <exclusion> of `g:a` to the direct dependency `dg:da`.
---@param text string
---@param dg string
---@param da string
---@param g string
---@param a string
---@return java-tools.pom.Edit|nil
function M.pom_exclude(text, dg, da, g, a)
  local pom = require('java-tools.tools.maven.pom')
  local info = pom.read(text)
  local dep = pom.find_dep(info, dg, da)

  if not dep or not dep.node.close_s then
    return nil
  end

  local unit = pom.indent_unit(text)
  local dep_row = util.offset_to_pos(text, dep.node.open_s)
  local lines = vim.split(text, '\n', { plain = true })
  local dep_indent = lines[dep_row + 1]:match('^%s*')
  local inner = dep_indent .. unit
  local excl = {
    inner .. unit .. '<exclusion>',
    inner .. unit .. unit .. '<groupId>' .. g .. '</groupId>',
    inner .. unit .. unit .. '<artifactId>' .. a .. '</artifactId>',
    inner .. unit .. '</exclusion>',
  }
  local exclusions = pom.child(dep.node, 'exclusions')

  if exclusions and exclusions.close_s then
    return { row = util.offset_to_pos(text, exclusions.close_s), del = 0, lines = excl }
  end

  local close_row = util.offset_to_pos(text, dep.node.close_s)
  local block = { inner .. '<exclusions>' }
  vim.list_extend(block, excl)
  table.insert(block, inner .. '</exclusions>')

  return { row = close_row, del = 0, lines = block }
end

---Edit that adds a Gradle dependency constraint pinning `g:a:v`.
---@param lines string[]
---@param kotlin boolean
---@param g string
---@param a string
---@param v string
---@return java-tools.pom.Edit|nil
function M.gradle_constraint(lines, kotlin, g, a, v)
  local build = require('java-tools.tools.gradle.build')
  local open_row, close_row = build.dependencies_block(lines)
  local line = kotlin and ('implementation("%s:%s:%s") { because("aligned by java-tools") }'):format(g, a, v)
    or ("implementation('%s:%s:%s') { because 'aligned by java-tools' }"):format(g, a, v)

  -- Reuse a constraints block inside dependencies.
  if open_row and close_row then
    for r = open_row + 1, close_row - 1 do
      if lines[r + 1]:match('^%s*constraints%s*{') then
        local indent = lines[r + 1]:match('^%s*') .. '    '
        return { row = r + 1, del = 0, lines = { indent .. line } }
      end
    end

    local indent = (lines[open_row + 1]:match('^%s*') or '') .. '    '

    return {
      row = close_row,
      del = 0,
      lines = { '', indent .. 'constraints {', indent .. '    ' .. line, indent .. '}' },
    }
  end

  return {
    row = #lines,
    del = 0,
    lines = { '', 'dependencies {', '    constraints {', '        ' .. line, '    }', '}' },
  }
end

---Edit that forces a version for every configuration.
---@param lines string[]
---@param kotlin boolean
---@param g string
---@param a string
---@param v string
---@return java-tools.pom.Edit
function M.gradle_force(lines, kotlin, g, a, v)
  local body = kotlin and ('configurations.all { resolutionStrategy.force("%s:%s:%s") }'):format(g, a, v)
    or ("configurations.all { resolutionStrategy.force '%s:%s:%s' }"):format(g, a, v)

  return { row = #lines, del = 0, lines = { '', body } }
end

---Edit that makes the build use `g:a:v`. A version declared directly wins over any
---management in Maven and with Spring's Gradle plugin, so that one changes when it
---exists. Otherwise Maven gets <dependencyManagement>, Gradle with the Spring plugin
---gets its `dependencyManagement { }` block, and plain Gradle gets a constraint.
---@param path string build file the diagnostic is in
---@param g string
---@param a string
---@param v string
---@return (java-tools.pom.Edit|{ file: string })|nil
function M.pin_edit(path, g, a, v)
  local edit = require('java-tools.tools.maven.edit')

  if vim.fs.basename(path) == 'pom.xml' then
    local text = edit.text(path)
    local pom = require('java-tools.tools.maven.pom')
    local direct = pom.find_dep(pom.read(text), g, a)

    if direct and direct.v then
      return pom.set_version(text, direct, v)
    end

    return M.pom_pin(text, g, a, v)
  end

  local build = require('java-tools.tools.gradle.build')
  local lines = edit.lines(path)
  local kotlin = path:match('%.kts$') ~= nil

  for _, d in ipairs(build.deps(lines)) do
    if d.g == g and d.a == a and d.v then
      return build.set_version(d, v)
    end

    if d.alias then
      local catalog = require('java-tools.tools.gradle.catalog')
      local set = catalog.read(require('java-tools.core.project').of(path).root)
      local entry = set and catalog.resolve(set, d.alias)
      local lib = entry and entry.item

      if entry and entry.kind == 'library' and lib.g == g and lib.a == a then
        local e = require('java-tools.tools.gradle.toml').catalog_set_version(entry.model.lines, lib, v)

        if e then
          e.file = entry.model.path
        end

        return e
      end
    end
  end

  if table.concat(lines, '\n'):find('io.spring.dependency-management', 1, true) then
    return M.gradle_dm_pin(lines, kotlin, g, a, v)
  end

  return M.gradle_constraint(lines, kotlin, g, a, v)
end

---Edit that pins a version in the Spring dependency-management plugin's block.
---@param lines string[]
---@param kotlin boolean
---@param g string
---@param a string
---@param v string
---@return java-tools.pom.Edit
function M.gradle_dm_pin(lines, kotlin, g, a, v)
  local entry = kotlin and ('dependency("%s:%s:%s")'):format(g, a, v) or ("dependency '%s:%s:%s'"):format(g, a, v)
  local depth, in_dm, dm_depth = 0, false, 0

  for i, line in ipairs(lines) do
    if not in_dm and depth == 0 and line:match('^%s*dependencyManagement%s*{') then
      in_dm, dm_depth = true, depth
    end

    for ch in line:gmatch('[{}]') do
      depth = depth + (ch == '{' and 1 or -1)
    end

    -- The inner `dependencies {` of the block.
    if in_dm and line:match('^%s*dependencies%s*{') and depth == dm_depth + 2 then
      return { row = i, del = 0, lines = { line:match('^%s*') .. '    ' .. entry } }
    end
  end

  return {
    row = #lines,
    del = 0,
    lines = { '', 'dependencyManagement {', '    dependencies {', '        ' .. entry, '    }', '}' },
  }
end

---Commands the code actions run.
M.commands = {
  ['java-tools.deps.pin'] = function(args)
    local path, g, a, v = args[1], args[2], args[3], args[4]
    local edit = require('java-tools.tools.maven.edit')
    local e = M.pin_edit(path, g, a, v)

    if e then
      edit.apply(e.file or path, { e })
      util.notify(('Pinned %s:%s to %s. Reimporting.'):format(g, a, v))
    else
      util.warn('Could not pin ' .. g .. ':' .. a)
    end
  end,
  ['java-tools.deps.exclude'] = function(args)
    local path, dg, da, g, a = unpack(args)
    local edit = require('java-tools.tools.maven.edit')
    local e = M.pom_exclude(edit.text(path), dg, da, g, a)

    if e then
      edit.apply(path, { e })
      util.notify(('Excluded %s:%s from %s:%s. Reimporting.'):format(g, a, dg, da))
    end
  end,
  ['java-tools.deps.force'] = function(args)
    local path, g, a, v = unpack(args)
    local edit = require('java-tools.tools.maven.edit')
    edit.apply(path, { M.gradle_force(edit.lines(path), path:match('%.kts$') ~= nil, g, a, v) })
    util.notify(('Forced %s:%s %s. Syncing.'):format(g, a, v))
  end,
}

return M
