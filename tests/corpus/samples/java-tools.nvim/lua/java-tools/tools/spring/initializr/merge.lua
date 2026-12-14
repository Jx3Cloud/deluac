---@mod java-tools.tools.spring.initializr.merge adding generated starters to a project
---
---@brief [[
---Compares the build file the Initializr generates with the project's and adds the
---dependencies, and the BOM imports they need, that the project lacks.
---@brief ]]

local edit = require('java-tools.tools.maven.edit')

local M = {}

---@param p java-tools.Project
---@param generated string text of the generated pom.xml or build.gradle
---@return string[] added `group:artifact` names
function M.merge(p, generated)
  if p.build == 'maven' then
    return M.merge_maven(vim.fs.joinpath(p.root, 'pom.xml'), generated)
  end

  local script

  for _, name in ipairs { 'build.gradle.kts', 'build.gradle' } do
    local f = vim.fs.joinpath(p.root, name)

    if require('java-tools.core.util').exists(f) then
      script = f
      break
    end
  end

  return script and M.merge_gradle(script, generated) or {}
end

---@param file string the project's pom.xml
---@param generated string
---@return string[]
function M.merge_maven(file, generated)
  local pom = require('java-tools.tools.maven.pom')
  local conflicts = require('java-tools.tools.maven.conflicts')
  local gen = pom.read(generated)
  local added = {}

  for _, d in ipairs(gen.deps) do
    local text = edit.text(file)
    local mine = pom.read(text)

    if d.managed then
      -- A BOM import, like spring-cloud-dependencies.
      local present = false

      for _, m in ipairs(mine.deps) do
        if m.managed and m.g == d.g and m.a == d.a then
          present = true
        end
      end

      if not present then
        local version = pom.resolve(gen, d.v)
        local e = conflicts.pom_pin(text, d.g, d.a, version or '')

        if e then
          -- pom_pin writes a plain entry; a BOM needs type and scope too.
          local unit = pom.indent_unit(text)

          for i, l in ipairs(e.lines) do
            local indent = l:match('^(%s*)</dependency>%s*$')

            if indent then
              table.insert(e.lines, i, indent .. unit .. '<type>pom</type>')
              table.insert(e.lines, i + 1, indent .. unit .. '<scope>import</scope>')
              break
            end
          end

          edit.apply(file, { e }, { reload = false })
          table.insert(added, d.g .. ':' .. d.a .. ' (BOM)')
        end
      end
    elseif not pom.find_dep(mine, d.g, d.a) then
      local e = pom.add_dependency(text, {
        g = d.g,
        a = d.a,
        v = d.v and pom.resolve(gen, d.v) or nil,
        scope = d.scope,
        optional = (pom.child_text(d.node, 'optional') == 'true') or nil,
      })

      if e then
        edit.apply(file, { e }, { reload = false })
        table.insert(added, d.g .. ':' .. d.a)
      end
    end
  end

  if #added > 0 then
    edit.reload(file)
  end

  return added
end

---@param script string build.gradle or build.gradle.kts
---@param generated string generated build.gradle (Groovy)
---@return string[]
function M.merge_gradle(script, generated)
  local build = require('java-tools.tools.gradle.build')
  local kotlin = script:match('%.kts$') ~= nil
  local added = {}

  for _, d in ipairs(build.deps(vim.split(generated, '\n', { plain = true }))) do
    if d.g then
      local notation = d.g .. ':' .. d.a .. (d.v and (':' .. d.v) or '')
      local e = build.add(edit.lines(script), kotlin, d.conf, notation)

      if e then
        edit.apply(script, { e }, { reload = false })
        table.insert(added, d.g .. ':' .. d.a)
      end
    end
  end

  -- BOM imports from the generated dependencyManagement block.
  -- Versions the generated script keeps in ext { set('springCloudVersion', "...") }.
  local ext = {}

  for name, value in generated:gmatch('set%(%s*[\'"]([%w_]+)[\'"]%s*,%s*[\'"]([^\'"]+)[\'"]%s*%)') do
    ext[name] = value
  end

  for bom in generated:gmatch('mavenBom%s*"([^"]+)"') do
    bom = bom:gsub('%${([%w_]+)}', function(name)
      return ext[name]
    end)
    local lines = edit.lines(script)
    local text = table.concat(lines, '\n')
    local coord = bom:match('^([^:]+:[^:]+)') or bom

    if not text:find(coord, 1, true) then
      local entry = kotlin and ('mavenBom("%s")'):format(bom) or ('mavenBom "%s"'):format(bom)
      edit.apply(script, {
        {
          row = #lines,
          del = 0,
          lines = { '', 'dependencyManagement {', '    imports {', '        ' .. entry, '    }', '}' },
        },
      }, { reload = false })
      table.insert(added, bom .. ' (BOM)')
    end
  end

  if #added > 0 then
    edit.reload(script)
  end

  return added
end

return M
