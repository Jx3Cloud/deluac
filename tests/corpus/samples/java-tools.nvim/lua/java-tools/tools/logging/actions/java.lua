---@mod java-tools.tools.logging.actions.java the actions that write Java
---
---@brief [[
---The request id filter, the MDC wrapper and task decorator with the executor that uses them, a
---logger for the current class, and the fix of every logging problem in the file. A new file
---goes in `<base package>.logging` with its imports in the project's layout. A file that
---exists is opened and left as it is.
---@brief ]]

local check = require('java-tools.tools.logging.check')
local fixes = require('java-tools.java.fixes')
local common = require('java-tools.tools.logging.actions.common')
local mdc = require('java-tools.tools.logging.mdc')
local templates = require('java-tools.tools.generate.templates')
local util = require('java-tools.core.util')

local M = {}

---@param facts java-tools.logging.Facts
---@param what string
---@return boolean ok
local function needs_spring(facts, what)
  if not facts.spring then
    util.warn(what .. ' is for Spring projects')
    return false
  end

  return true
end

---@param facts java-tools.logging.Facts
---@return boolean ok
local function needs_slf4j(facts)
  if not facts.has_slf4j then
    util.warn('No SLF4J in this project. Add spring-boot-starter or org.slf4j:slf4j-api first.')
    return false
  end

  return true
end

---The options of a new file in the logging package.
---@param root string
---@param facts java-tools.logging.Facts
---@param cls string
---@return java-tools.logging.FilterOpts
local function opts(root, facts, cls)
  local base = common.base_package(root)

  return {
    pkg = base and (base .. '.logging') or 'logging',
    cls = cls,
    root = root,
    jakarta = facts.jakarta,
    key = mdc.DEFAULT,
    header = 'X-Request-Id',
  }
end

---Writes a new class unless it exists.
---@param root string
---@param o java-tools.generate.Opts
---@param lines string[]
---@return string path, boolean created
local function write(root, o, lines)
  local path = templates.path_for(common.sources(root), o.pkg, o.cls)

  if util.exists(path) then
    return path, false
  end

  util.write_file(path, table.concat(lines, '\n') .. '\n')

  return path, true
end

---Adds the request id filter.
function M.filter()
  local root, facts = common.root(), common.facts()

  if not needs_spring(facts, 'The request id filter') then
    return
  elseif not facts.web then
    util.warn('No Spring MVC or WebFlux in this project to put a filter on')
    return
  end

  local reactive = facts.web == 'reactive'
  local o = opts(root, facts, reactive and 'RequestIdWebFilter' or 'RequestIdFilter')
  local lines = require('java-tools.tools.logging.java.filter')[facts.web](o)
  local path, created = write(root, o, lines)

  vim.cmd.edit(vim.fn.fnameescape(path))
  util.notify(created and ('Created %s. Add [%%X{%s}] to your log pattern.'):format(o.cls, o.key) or o.cls .. ' exists')

  if facts.tracing then
    util.notify('Micrometer Tracing puts traceId and spanId in the MDC. logging.pattern.correlation shows them.')
  end
end

---Adds `MdcWrapper`.
function M.wrapper()
  local root, facts = common.root(), common.facts()

  if not needs_slf4j(facts) then
    return
  end

  local o = opts(root, facts, 'MdcWrapper')
  local path, created = write(root, o, require('java-tools.tools.logging.java.threads').wrapper(o))

  vim.cmd.edit(vim.fn.fnameescape(path))
  util.notify(created and 'Created MdcWrapper' or 'MdcWrapper exists')
end

---The first source that defines an executor, other than the generated one.
---@param root string
---@return string|nil
local function executor_in(root)
  for _, dir in ipairs(require('java-tools.core.project').source_dirs(root, 'main')) do
    for _, path in ipairs(util.find_files(dir, '%.java$')) do
      local text = util.read_file(path) or ''

      if text:find('new ThreadPoolTaskExecutor', 1, true) and not text:find('MdcTaskDecorator', 1, true) then
        return path
      end
    end
  end
end

---Adds the task decorator, and the executor for `@Async` that uses it.
function M.decorator()
  local root, facts = common.root(), common.facts()

  if not needs_spring(facts, 'The task decorator') then
    return
  end

  local threads = require('java-tools.tools.logging.java.threads')
  local wrapper = opts(root, facts, 'MdcWrapper')
  local decorator = opts(root, facts, 'MdcTaskDecorator')

  write(root, wrapper, threads.wrapper(wrapper))

  local path, created = write(root, decorator, threads.decorator(decorator, wrapper.cls))
  local existing = executor_in(root)

  if existing then
    util.warn(
      ('%s has a ThreadPoolTaskExecutor. Give it executor.setTaskDecorator(new MdcTaskDecorator()).'):format(
        vim.fn.fnamemodify(existing, ':.')
      )
    )
  else
    local config = opts(root, facts, 'AsyncConfig')

    write(root, config, threads.executor(config, decorator.cls))
  end

  vim.cmd.edit(vim.fn.fnameescape(path))
  util.notify(created and 'Created MdcTaskDecorator, which carries the MDC into @Async' or 'MdcTaskDecorator exists')
end

---The server context and file of the current buffer.
---@return java-tools.server.Ctx|nil
local function context()
  return require('java-tools.core.server.context').of(vim.uri_from_bufnr(0))
end

---Adds a logger to the class under the cursor.
function M.logger()
  local facts = common.facts()
  local ctx = context()

  if not ctx or vim.bo.filetype ~= 'java' or not needs_slf4j(facts) then
    return
  end

  local file = require('java-tools.tools.concurrency.analysis').new(ctx)
  local field = require('java-tools.tools.logging.check.field')
  local row, col = unpack(vim.api.nvim_win_get_cursor(0))
  local pos = ctx.starts[row] + col

  file.facts = facts

  if not field.top_type(file, pos) then
    local first = file:parsed().types[1]

    pos = first and first.s or pos
  end

  local found = field.for_position(file, pos)

  if not found then
    util.warn('No class here to put a logger in')
  elseif #found.edits == 0 then
    util.notify('This class has a logger already: ' .. found.name)
  else
    vim.lsp.util.apply_workspace_edit(fixes.workspace_edit(ctx, found.edits, found.imports), 'utf-16')
    util.notify('Added the logger ' .. found.name)
  end
end

---Fixes every logging problem of the file that is safe to fix together.
function M.fix()
  local ctx = context()
  local fix = ctx and check.fix_all(ctx)

  if not fix then
    util.notify('Nothing to fix in the logging of this file')
    return
  end

  vim.lsp.util.apply_workspace_edit(fix.edit, 'utf-16')
  util.notify(('Fixed %d place%s'):format(fix.count, fix.count == 1 and '' or 's'))
end

return M
