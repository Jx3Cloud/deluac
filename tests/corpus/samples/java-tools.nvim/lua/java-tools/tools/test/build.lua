---@mod java-tools.tools.test.build tests through Maven or Gradle
---
---@brief [[
---With `tools.test.runner = 'build'`, tests run through `mvn test -Dtest=...` or
---`gradle test --tests ...`, and results come from the JUnit XML reports the build
---writes (target/surefire-reports, build/test-results).
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---Unescapes XML entities.
---@param s string
---@return string
local function unxml(s)
  return (
    s:gsub('&lt;', '<')
      :gsub('&gt;', '>')
      :gsub('&quot;', '"')
      :gsub('&apos;', "'")
      :gsub('&#(%d+);', function(n)
        return string.char(tonumber(n) % 256)
      end)
      :gsub('&amp;', '&')
  )
end

---Parses a JUnit XML report into results.
---@param xml string
---@return java-tools.test.Result[]
function M.parse_report(xml)
  local results = {}
  local pos = 1

  -- Walk the test cases one by one: some are self-closing, some have a body.
  while true do
    local s, e, attrs = xml:find('<testcase(%s[^>]-)>', pos)

    if not s then
      break
    end

    if attrs:sub(-1) == '/' then
      table.insert(results, { attrs = attrs:sub(1, -2), body = '' })
      pos = e + 1
    else
      local close = xml:find('</testcase>', e + 1, true)
      table.insert(results, { attrs = attrs, body = xml:sub(e + 1, (close or #xml + 1) - 1) })
      pos = (close or #xml) + 1
    end
  end

  local out = {}

  for _, tc in ipairs(results) do
    local name = tc.attrs:match('%sname="([^"]*)"') or '?'
    local class = tc.attrs:match('%sclassname="([^"]*)"') or '?'
    local time = tonumber(tc.attrs:match('%stime="([^"]*)"') or '')
    local r = {
      id = class .. '#' .. name,
      name = name,
      class = unxml(class),
      method = unxml(name),
      status = 'passed',
      duration = time and time * 1000 or nil,
      trace = {},
      suite = false,
    }

    local fail_attrs, fail_body = tc.body:match('<failure([^>]*)>(.-)</failure>')
    fail_attrs = fail_attrs or tc.body:match('<failure([^>]*)/>')

    if not fail_attrs then
      fail_attrs, fail_body = tc.body:match('<error([^>]*)>(.-)</error>')
      fail_attrs = fail_attrs or tc.body:match('<error([^>]*)/>')
    end

    if fail_attrs then
      r.status = 'failed'
      local msg = unxml(fail_attrs:match('message="([^"]*)"') or '')
      local typ = fail_attrs:match('type="([^"]*)"')

      -- Gradle's message already starts with the exception type, surefire's doesn't.
      if typ and not vim.startswith(msg, typ) then
        msg = typ .. (msg ~= '' and (': ' .. msg) or '')
      end

      r.message = msg
      r.trace =
        vim.split(unxml((fail_body or ''):gsub('^<!%[CDATA%[', ''):gsub('%]%]>$', '')), '\n', { trimempty = true })
      r.expected, r.actual = msg:match('expected: <(.-)> but was: <(.-)>')
    elseif tc.body:find('<skipped') then
      r.status = 'skipped'
    end

    table.insert(out, r)
  end

  return out
end

---Report folders of a project.
---@param root string
---@param build string
---@return string[]
local function report_dirs(root, build)
  local dirs = {}
  local rel = build == 'maven' and { 'target/surefire-reports', 'target/failsafe-reports' }
    or { 'build/test-results/test' }

  for _, f in ipairs(require('java-tools.core.project').get(root).build_files) do
    for _, r in ipairs(rel) do
      local d = vim.fs.joinpath(vim.fs.dirname(f), r)

      if not vim.list_contains(dirs, d) then
        table.insert(dirs, d)
      end
    end
  end

  return dirs
end

---Builds the filter argument from test items.
---@param items table[]
---@param build string
---@return string[]
function M.filter_args(items, build)
  local maven, gradle = {}, {}

  for _, item in ipairs(items) do
    local class, method = item.fullName:match('^(.-)#(.-)%(')
    class = class or item.fullName

    if build == 'maven' then
      table.insert(maven, method and (class .. '#' .. method) or class)
    else
      vim.list_extend(gradle, { '--tests', method and (class .. '.' .. method) or class })
    end
  end

  if build == 'maven' then
    return { '-Dtest=' .. table.concat(maven, ','), '-Dsurefire.failIfNoSpecifiedTests=false' }
  end

  return gradle
end

---Runs items through the build tool, then reads the reports.
---@param run java-tools.test.Run
---@param items table[]
---@param finish fun(run: java-tools.test.Run)
function M.run(run, items, finish)
  local project = require('java-tools.core.project').get(run.root)
  local cmd = require('java-tools.core.project').build_cmd(run.root)

  if not cmd then
    util.error('No Maven or Gradle build here')
    return
  end

  if project.build == 'maven' then
    vim.list_extend(cmd, { '-q', 'test' })
  else
    vim.list_extend(cmd, { 'test', '--console=plain' })
  end

  vim.list_extend(cmd, M.filter_args(items, project.build))

  local since = os.time()
  run.cmd = cmd
  run.parser = require('java-tools.tools.test.protocol').new()

  local collect = require('java-tools.tools.test.output').collector(run)

  local opts = { cwd = run.root, text = true, stdout = collect, stderr = collect }

  run.process = require('java-tools.core.children').track(vim.system(cmd, opts, function(res)
    vim.schedule(function()
      run.exit_code = res.code

      for _, dir in ipairs(report_dirs(run.root, project.build)) do
        for _, f in ipairs(util.glob(dir, 'TEST-*.xml')) do
          if (util.mtime(f) or 0) >= since - 1 then
            for _, r in ipairs(M.parse_report(util.read_file(f) or '')) do
              run.parser.results[r.id] = r
              table.insert(run.parser.order, r.id)
            end
          end
        end
      end

      finish(run)
    end)
  end))
end

return M
