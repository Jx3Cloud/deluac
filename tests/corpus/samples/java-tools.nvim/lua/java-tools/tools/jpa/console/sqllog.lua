---@mod java-tools.tools.jpa.console.sqllog SQL logging of a running app
---
---@brief [[
---Restarts an app of the run tool with Hibernate SQL logging, through environment variables
---of that run only, so no file of the project changes, and reports the statements grouped by
---request with the N+1 selects flagged.
---
---The log goes to a file under stdpath('state') in a format `nplus1` reads, so the terminal
---width never wraps a statement. The app's usual console output is unchanged.
---@brief ]]

local async = require('java-tools.core.async')
local nplus1 = require('java-tools.tools.jpa.console.nplus1')
local util = require('java-tools.core.util')

local M = {}

local sessions = {} ---@type table<integer, string> Log file by app id.

---The environment that turns the logging on. It goes through SPRING_APPLICATION_JSON, since
---an environment variable per level would be read in lower case and miss `org.hibernate.SQL`.
---@param file string
---@return table<string, string>
function M.env(file)
  return {
    SPRING_APPLICATION_JSON = vim.json.encode {
      logging = {
        level = {
          ['org.hibernate.SQL'] = 'DEBUG',
          ['org.springframework.web.servlet.DispatcherServlet'] = 'DEBUG',
        },
        file = { name = file },
        pattern = { file = '%d{HH:mm:ss.SSS} [%t] %p %logger : %m%n' },
      },
    },
  }
end

---@param root string
---@param name string
---@return string
local function log_file(root, name)
  local dir =
    vim.fs.joinpath(vim.fn.stdpath('state') --[[@as string]], 'java-tools', 'jpa-sql', vim.fn.sha256(root):sub(1, 16))
  vim.fn.mkdir(dir, 'p', tonumber('700', 8))

  return vim.fs.joinpath(dir, (name:gsub('[^%w._-]+', '_')) .. '.log')
end

---The lines of a report.
---@param requests java-tools.jpa.Request[]
---@param model java-tools.index.Model
---@return string[] lines, table<integer, string> files Source file by line number.
function M.render(requests, model)
  local lines, files = {}, {}

  if #requests == 0 then
    return { 'No SQL logged yet. Call the app, then press r to read the log again.' }, files
  end

  for _, r in ipairs(requests) do
    local flagged = #r.findings > 0 and ('  %d N+1'):format(#r.findings) or ''
    table.insert(lines, ('%s  %d statements%s'):format(r.label, #r.statements, flagged))

    for _, f in ipairs(r.findings) do
      local what = f.entity and (f.entity .. ' loaded by ' .. f.column) or ('by ' .. f.column)
      table.insert(lines, ('  N+1: %d x %s'):format(f.count, what))
      table.insert(lines, '    ' .. f.sql)

      if f.place then
        local simple = f.place:match('([%w_$]+)$')
        local found = model.types[simple] and model.types[simple][1]
        table.insert(lines, '    near ' .. f.place .. (found and ' (<CR> opens it)' or ''))
        files[#lines] = found and found.path
      end
    end

    table.insert(lines, '')
  end

  return lines, files
end

local report_buf ---@type integer|nil

---Opens the report of an app.
---@param root string
---@param file string
local function report(root, file)
  local model = require('java-tools.java.index').model(root)
  local lines, files = M.render(nplus1.analyze(vim.fn.readfile(file), model), model)

  if not (report_buf and vim.api.nvim_buf_is_valid(report_buf)) then
    report_buf = vim.api.nvim_create_buf(false, true)
    vim.bo[report_buf].bufhidden = 'hide'
    vim.bo[report_buf].swapfile = false
    pcall(vim.api.nvim_buf_set_name, report_buf, 'java-tools://jpa/sql-log')
  end

  local buf = report_buf

  vim.bo[buf].modifiable = true
  vim.api.nvim_buf_set_lines(buf, 0, -1, false, lines)
  vim.bo[buf].modifiable = false

  vim.keymap.set('n', 'r', function()
    report(root, file)
  end, { buffer = buf, desc = 'Read the log again' })
  vim.keymap.set('n', 'q', '<cmd>close<cr>', { buffer = buf, desc = 'Close' })
  vim.keymap.set('n', '<CR>', function()
    local path = files[vim.api.nvim_win_get_cursor(0)[1]]

    if path then
      vim.cmd.edit(vim.fn.fnameescape(path))
    end
  end, { buffer = buf, desc = 'Open the class that triggered it' })

  if #util.wins_of(buf) == 0 then
    vim.cmd('botright split')
    vim.api.nvim_win_set_buf(0, buf)
  end
end

---Runs an app with SQL logging, or reports on the one that already has it.
---@param root string
function M.open(root)
  local process = require('java-tools.tools.run.process')

  async.run(function()
    local running = vim.tbl_filter(function(app)
      return app.root == root and (app.status == 'running' or app.status == 'starting')
    end, process.list())

    for _, app in ipairs(running) do
      if sessions[app.id] then
        return report(root, sessions[app.id])
      end
    end

    local cfg = M.choose(root, running)

    if not cfg then
      return
    end

    local file = log_file(root, cfg.name)
    vim.fn.delete(file)

    cfg = vim.deepcopy(cfg)
    cfg.env = vim.tbl_extend('force', cfg.env or {}, M.env(file))

    local app = process.start(cfg, root)

    if app then
      sessions[app.id] = file
      util.notify('Started ' .. cfg.name .. ' with SQL logging. Call it, then :Java jpa sql-log reads the log.')
    end
  end)
end

---The configuration to run: the one of a running app, after asking, or one you pick.
---@param root string
---@param running java-tools.run.App[]
---@return java-tools.run.Config|nil
function M.choose(root, running)
  local configs = require('java-tools.tools.run.configs')

  if #running > 0 then
    local app = running[1]
    local yes = ('Restart %s with SQL logging'):format(app.name)

    return async.select({ yes, 'Cancel' }, { prompt = 'The app runs without SQL logging' }) == yes and app.cfg or nil
  end

  local names = vim.tbl_map(function(c)
    return c.name
  end, configs.load(root).configs)

  if #names == 0 then
    util.warn('No run configuration. Run the app once with :Java run run, then :Java jpa sql-log.')
    return nil
  end

  local name = #names == 1 and names[1] or async.select(names, { prompt = 'Run with SQL logging' })

  return name and configs.get(root, name) or nil
end

return M
