---@mod java-tools.tools.test.coverage line coverage
---
---@brief [[
---Runs tests with the JaCoCo agent from the vscode-java-test install, then asks
---jdtls for the coverage of each main source file and marks lines in the sign
---column: covered green, partly covered (a branch never taken) yellow, missed red.
---
---A line counts as covered when any of it ran. Only main sources count, since tests
---covering themselves would only inflate the numbers. `:Java test coverage-report`
---lists every file with its percentage and missed lines in the quickfix list, worst
---first.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

M.ns = vim.api.nvim_create_namespace('java-tools.test.coverage')

---@class java-tools.test.FileCoverage
---@field path string
---@field covered integer Lines that ran, fully or partly.
---@field total integer Lines with code.
---@field lines table<integer, 'covered'|'partly'|'missed'> By 1-based line number.

---Coverage of the last run, by file path.
---@type table<string, java-tools.test.FileCoverage>
M.files = {}

local SIGNS = {
  covered = 'DiagnosticOk',
  partly = 'DiagnosticWarn',
  missed = 'DiagnosticError',
}

---Folder of the coverage data of a project. jdtls reads `jacoco.exec` inside it.
---@param run java-tools.test.Run
---@return string
local function base_dir(run)
  return vim.fs.joinpath(
    vim.fn.stdpath('cache') --[[@as string]],
    'java-tools',
    'jacoco',
    vim.fn.sha256(run.root):sub(1, 8)
  )
end

---@param run java-tools.test.Run
---@return string
local function exec_file(run)
  return vim.fs.joinpath(base_dir(run), 'jacoco.exec')
end

---JVM arguments that load the agent.
---@param run java-tools.test.Run
---@return string[]
function M.vm_args(run)
  local dir = require('java-tools.core.install').path('java_test')

  if not dir then
    return {}
  end

  local agent = vim.fs.joinpath(dir, 'extension', 'server', 'jacocoagent.jar')
  local file = exec_file(run)
  vim.fn.mkdir(vim.fs.dirname(file), 'p')
  os.remove(file)

  return { ('-javaagent:%s=destfile=%s,append=false'):format(agent, file) }
end

---A file path from a URI, also from Java's `file:/x` form.
---@param uri string
---@return string
function M.path_of(uri)
  if uri:match('^file:/[^/]') then
    uri = 'file:///' .. uri:sub(7)
  end

  return vim.fs.normalize(vim.uri_to_fname(uri))
end

---What a line of the coverage detail says.
---@param line table
---@return 'covered'|'partly'|'missed'
local function state_of(line)
  if (line.hit or 0) == 0 then
    return 'missed'
  end

  for _, b in ipairs(line.branchCoverages or {}) do
    if (b.hit or 0) == 0 then
      return 'partly'
    end
  end

  return 'covered'
end

---Turns jdtls' coverage detail into per-file coverage.
---@param detail table[] answer of vscode.java.test.jacoco.getCoverageDetail
---@return table<string, java-tools.test.FileCoverage>
function M.summarize(detail)
  local files = {}

  for _, src in ipairs(detail) do
    local uri = src.uriString or src.uri

    if uri then
      local file = { path = M.path_of(uri), covered = 0, total = 0, lines = {} }

      for _, line in ipairs(src.lineCoverages or {}) do
        local state = state_of(line)
        file.lines[line.lineNumber or line.line] = state
        file.total = file.total + 1

        if state ~= 'missed' then
          file.covered = file.covered + 1
        end
      end

      files[file.path] = file
    end
  end

  return files
end

---Line numbers as short ranges: `7, 12-14, 20`.
---@param lines integer[]
---@return string
local function ranges(lines)
  table.sort(lines)
  local parts = {}
  local i = 1

  while i <= #lines do
    local j = i

    while lines[j + 1] == lines[j] + 1 do
      j = j + 1
    end

    table.insert(parts, i == j and tostring(lines[i]) or (lines[i] .. '-' .. lines[j]))
    i = j + 1
  end

  return table.concat(parts, ', ')
end

---Quickfix items, one per file, least covered first.
---@param files table<string, java-tools.test.FileCoverage>
---@return table[]
function M.report_items(files)
  local list = vim.tbl_values(files)

  table.sort(list, function(a, b)
    local pa = a.total > 0 and a.covered / a.total or 1
    local pb = b.total > 0 and b.covered / b.total or 1

    if pa ~= pb then
      return pa < pb
    end

    return a.path < b.path
  end)

  local items = {}

  for _, f in ipairs(list) do
    local missed, partly = {}, {}

    for line, state in pairs(f.lines) do
      if state == 'missed' then
        table.insert(missed, line)
      elseif state == 'partly' then
        table.insert(partly, line)
      end
    end

    local text = ('%d%% (%d/%d lines)'):format(
      f.total > 0 and math.floor(f.covered / f.total * 100) or 100,
      f.covered,
      f.total
    )

    if #missed > 0 then
      text = text .. ', missed ' .. ranges(missed)
    end

    if #partly > 0 then
      text = text .. ', partly ' .. ranges(partly)
    end

    local first = #missed > 0 and math.min(unpack(missed)) or (#partly > 0 and math.min(unpack(partly)) or 1)
    table.insert(items, { filename = f.path, lnum = first, col = 1, text = text, type = #missed > 0 and 'W' or 'I' })
  end

  return items
end

---Draws coverage marks into a buffer.
---@param buf integer
function M.draw(buf)
  vim.api.nvim_buf_clear_namespace(buf, M.ns, 0, -1)
  local name = vim.api.nvim_buf_get_name(buf)
  local file = name ~= '' and M.files[vim.fs.normalize(name)]

  if not file then
    return
  end

  local count = vim.api.nvim_buf_line_count(buf)

  for line, state in pairs(file.lines) do
    if line >= 1 and line <= count then
      pcall(vim.api.nvim_buf_set_extmark, buf, M.ns, line - 1, 0, {
        sign_text = '▎',
        sign_hl_group = SIGNS[state],
        priority = 5,
      })
    end
  end
end

---Loads coverage of the run and draws it in open buffers.
---@param run java-tools.test.Run
function M.load(run)
  if not util.exists(exec_file(run)) then
    util.warn('No coverage data was written')
    return
  end

  local project = run.args and run.args.projectName or vim.fs.basename(run.root)
  local jdtls = require('java-tools.core.jdtls')

  jdtls.execute('vscode.java.test.jacoco.getCoverageDetail', { project, base_dir(run) }, function(err, res)
    if err or type(res) ~= 'table' then
      util.error('Could not read coverage: ' .. (err and err.message or 'no answer'))
      return
    end

    M.files = M.summarize(res)
    local covered, total = 0, 0

    for _, f in pairs(M.files) do
      covered = covered + f.covered
      total = total + f.total
    end

    for _, buf in ipairs(vim.api.nvim_list_bufs()) do
      if vim.api.nvim_buf_is_loaded(buf) then
        M.draw(buf)
      end
    end

    if not M.autocmd then
      M.autocmd = vim.api.nvim_create_autocmd('BufWinEnter', {
        pattern = '*.java',
        callback = function(a)
          M.draw(a.buf)
        end,
      })
    end

    util.notify(
      ('Coverage: %d of %d lines (%.0f%%) in %d files. :Java test coverage-report lists them.'):format(
        covered,
        total,
        total > 0 and covered / total * 100 or 0,
        vim.tbl_count(M.files)
      )
    )
  end, run.buf)
end

---Puts the per-file coverage in the quickfix list and opens it.
function M.report()
  if next(M.files) == nil then
    util.warn('No coverage yet. Run :Java test coverage first.')
    return
  end

  vim.fn.setqflist({}, ' ', { title = 'Coverage', items = M.report_items(M.files) })
  vim.cmd('botright copen')
end

function M.clear()
  M.files = {}

  for _, buf in ipairs(vim.api.nvim_list_bufs()) do
    if vim.api.nvim_buf_is_loaded(buf) then
      vim.api.nvim_buf_clear_namespace(buf, M.ns, 0, -1)
    end
  end

  if M.autocmd then
    pcall(vim.api.nvim_del_autocmd, M.autocmd)
    M.autocmd = nil
  end
end

return M
