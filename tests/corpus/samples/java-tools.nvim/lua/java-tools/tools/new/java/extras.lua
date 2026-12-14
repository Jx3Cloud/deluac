---@mod java-tools.tools.new.java.extras .gitignore and README of a new project
---
---@brief [[
---The README says how to build, test and run the project in plain words, with the commands
---of the tool and shape, the wrapper's when the project has one.
---@brief ]]

local sources = require('java-tools.tools.new.java.sources')

local M = {}

---@param spec java-tools.new.Spec
---@return string
function M.gitignore(spec)
  local lines = spec.tool == 'maven' and { 'target/' } or { '.gradle/', 'build/' }

  if spec.tool == 'gradle-kotlin' then
    table.insert(lines, '.kotlin/')
  end

  vim.list_extend(lines, { '*.class', 'out/', '', '.classpath', '.project', '.settings/', '.vscode/' })

  return table.concat(lines, '\n') .. '\n'
end

---@param n integer
---@param word string
---@return string
local function count(n, word)
  return ('%d %s%s'):format(n, word, n == 1 and '' or 's')
end

---The names of modules as prose: `a`, `b` and `c`.
---@param modules java-tools.new.Module[]
---@return string
local function words(modules)
  local names = vim.tbl_map(function(m)
    return '`' .. m.name .. '`'
  end, modules)

  if #names == 1 then
    return names[1]
  end

  return table.concat(names, ', ', 1, #names - 1) .. ' and ' .. names[#names]
end

---What the project is, in a sentence.
---@param spec java-tools.new.Spec
---@param tool string
---@return string
local function summary(spec, tool)
  local libs, apps = {}, {}

  for _, m in ipairs(spec.modules) do
    table.insert(m.kind == 'lib' and libs or apps, m)
  end

  local what

  if spec.single then
    what = #libs == 1 and 'library' or 'application'
    return ('A small %s for Java %d, built with %s.'):format(what, spec.java, tool)
  end

  local parts = {}

  if #libs > 0 then
    table.insert(parts, (count(#libs, 'library'):gsub('librarys', 'libraries')))
  end

  if #apps > 0 then
    table.insert(parts, count(#apps, 'application'))
  end

  return ('A Java %d project with %s, built with %s.'):format(spec.java, table.concat(parts, ' and '), tool)
end

---The README, written for the commands of the wrapper when `wrapper` is set.
---@param spec java-tools.new.Spec
---@param wrapper boolean the project has `mvnw` or `gradlew`
---@return string
function M.readme(spec, wrapper)
  local maven = spec.tool == 'maven'
  local tool = maven and 'Maven' or 'Gradle'
  local cmd = maven and (wrapper and './mvnw' or 'mvn') or (wrapper and './gradlew' or 'gradle')
  local out = { '# ' .. spec.name, '', summary(spec, tool), '' }

  if not spec.single then
    vim.list_extend(out, { '## Modules', '' })

    for _, m in ipairs(spec.modules) do
      local line = ('- `%s`, %s'):format(m.name, m.kind == 'lib' and 'a library' or 'an application')

      if #m.deps > 0 then
        line = line .. ' that uses ' .. words(m.deps)
      end

      table.insert(out, line)
    end

    table.insert(out, '')
  end

  vim.list_extend(out, {
    '## Build and test',
    '',
    '    ' .. cmd .. (maven and ' verify' or ' build'),
    '',
    'This compiles the code and runs the tests' .. (spec.single and '.' or ' of every module.'),
    '',
  })

  local apps = vim.tbl_filter(function(m)
    return m.kind == 'app'
  end, spec.modules)

  if #apps == 0 then
    table.insert(out, 'A library has nothing to run. Add it to another build, or call it from its tests.')
    table.insert(out, '')
  else
    table.insert(out, '## Run')
    table.insert(out, '')

    for _, m in ipairs(apps) do
      local run

      if maven then
        run = spec.single and 'mvn -q compile exec:java' or ('mvn -q -pl %s -am compile exec:java'):format(m.name)
        run = (run:gsub('^mvn', cmd))
      else
        run = cmd .. (spec.single and ' run' or (' :%s:run'):format(m.name))
      end

      if #apps > 1 then
        table.insert(out, ('The `%s` application:'):format(m.name))
        table.insert(out, '')
      end

      vim.list_extend(out, { '    ' .. run, '', 'It prints `' .. sources.output(m, 'world') .. '`.', '' })
    end

    table.insert(
      out,
      'Pass a name to greet someone else, for example `' .. (maven and '-Dexec.args=Ada' or '--args=Ada') .. '`.'
    )
    table.insert(out, '')
  end

  table.remove(out)

  return table.concat(out, '\n') .. '\n'
end

return M
