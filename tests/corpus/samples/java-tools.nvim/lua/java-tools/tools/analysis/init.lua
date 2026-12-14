---@mod java-tools.tools.analysis static analysis
---
---@brief [[
---Error Prone, SpotBugs, PMD and Checkstyle findings as diagnostics, from the tools the
---project's own build configures, run through Maven or Gradle so versions and rules are
---the project's. Nothing is installed and no copy of a tool is used.
---
---  `:Java analysis run`       run every configured tool for the project
---  `:Java analysis file`      run them for the module of this file
---  `:Java analysis clear`     remove the findings
---  `:Java analysis quickfix`  list the findings in the quickfix window
---  `:Java analysis suppress`  suppress the finding under the cursor
---  `:Java analysis docs`      open the rule's documentation
---  `:Java analysis setup`     add SpotBugs or PMD to a build that has none
---
---Findings carry the tool as their source (`errorprone`, `spotbugs`, `pmd`,
---`checkstyle`) and the rule as their code, in a diagnostics namespace of their own.
---They stay until the next run and show again when a file is opened. Code actions on a
---finding suppress it or open its docs.
---
---Options, under `tools.analysis`:
--->lua
---  vim.g.java_tools = {
---    tools = {
---      analysis = {
---        on_save = false, -- run the tools for the module of a Java file when saving it
---      },
---    },
---  }
---<
---
---A project that was never trusted is not built unless you answer yes when asked, and
---on_save never asks.
---@brief ]]

local config = require('java-tools.config.internal')
local detect = require('java-tools.tools.analysis.detect')
local project = require('java-tools.core.project')
local store = require('java-tools.tools.analysis.store')
local suppress = require('java-tools.tools.analysis.suppress')
local util = require('java-tools.core.util')

local M = {
  desc = 'Error Prone, SpotBugs, PMD and Checkstyle findings from the project build',
}

---@return java-tools.Project
local function current()
  return project.of(0)
end

---@param opts? { scope?: boolean }
local function run(opts)
  local p = current()
  local path = vim.api.nvim_buf_get_name(0)

  require('java-tools.tools.analysis.run').run(p.root, { scope = opts and opts.scope and detect.module_of(p, path) })
end

---Opens the page of a finding. The address comes from a report the build wrote, so only a
---web link opens, never a file or a program's own scheme.
---@param url any
---@return boolean opened
function M.open_link(url)
  if type(url) ~= 'string' or not url:match('^https?://[^%s%c]+$') then
    util.warn('Not a web link, so it was not opened: ' .. tostring(url):sub(1, 100))
    return false
  end

  vim.ui.open(url)

  return true
end

---The code actions at the cursor.
---@return lsp.CodeAction[]
local function actions_at_cursor()
  local row, col = unpack(vim.api.nvim_win_get_cursor(0))
  local position = { line = row - 1, character = col }
  local ctx = require('java-tools.core.server.context').of(vim.uri_from_bufnr(0), position)

  return ctx and suppress.code_actions(ctx, { start = position, ['end'] = position }) or {}
end

---Picks one of `items` when there are several.
---@generic T
---@param items T[]
---@param prompt string
---@param label fun(item: T): string
---@param cb fun(item: T)
local function choose(items, prompt, label, cb)
  if #items == 1 then
    return cb(items[1])
  end

  vim.ui.select(items, { prompt = prompt, format_item = label }, function(item)
    if item then
      cb(item)
    end
  end)
end

M.actions = {
  run = {
    desc = 'Run the analysis tools the build configures',
    impl = function()
      run()
    end,
  },
  file = {
    desc = 'Run the analysis tools for the module of this file',
    impl = function()
      run { scope = true }
    end,
  },
  clear = {
    desc = 'Remove the analysis findings',
    impl = function()
      store.clear()
    end,
  },
  quickfix = {
    desc = 'List the analysis findings in the quickfix window',
    impl = function()
      if store.quickfix(current().root) == 0 then
        util.notify('No analysis findings')
      end
    end,
  },
  suppress = {
    desc = 'Suppress the finding under the cursor',
    impl = function()
      local fixes = vim.tbl_filter(function(a)
        return a.edit ~= nil
      end, actions_at_cursor())

      if #fixes == 0 then
        return util.notify('Nothing to suppress here')
      end

      choose(fixes, 'Suppress', function(a)
        return a.title
      end, function(a)
        vim.lsp.util.apply_workspace_edit(a.edit, 'utf-16')
      end)
    end,
  },
  docs = {
    desc = 'Open the documentation of the finding under the cursor',
    impl = function()
      local links = vim.tbl_filter(function(a)
        return a.command ~= nil and a.command.command == suppress.DOCS_COMMAND
      end, actions_at_cursor())

      if #links == 0 then
        return util.notify('No finding with documentation here')
      end

      choose(links, 'Docs', function(a)
        return a.title
      end, function(a)
        M.open_link(a.command.arguments[1])
      end)
    end,
  },
  setup = {
    desc = 'Add SpotBugs or PMD to the build',
    impl = function()
      require('java-tools.tools.analysis.setup').pick(current().root)
    end,
  },
}

M.keys = {
  { 'aa', 'run' },
  { 'af', 'file' },
  { 'ac', 'clear' },
  { 'aq', 'quickfix' },
  { 'as', 'suppress' },
  { 'ad', 'docs' },
  { 'aS', 'setup' },
}

M.server = {
  code_actions = suppress.code_actions,
  commands = {
    [suppress.DOCS_COMMAND] = function(args)
      M.open_link(args[1])
    end,
    [suppress.ALLOW_COMMAND] = function(args)
      local ok, why = require('java-tools.tools.analysis.checkstyle').allow(args[1])

      util.notify(ok and 'Checkstyle now allows @SuppressWarnings' or ('Could not edit the configuration: ' .. why))
    end,
    [suppress.EXPLAIN_COMMAND] = function(args)
      util.notify(args[1])
    end,
  },
}

function M.setup()
  local group = vim.api.nvim_create_augroup('java-tools.analysis', { clear = true })

  vim.api.nvim_create_autocmd({ 'BufReadPost', 'BufWinEnter' }, {
    group = group,
    pattern = '*.java',
    callback = function(args)
      store.show(args.buf)
    end,
  })

  vim.api.nvim_create_autocmd('BufWritePost', {
    group = group,
    pattern = '*.java',
    callback = function(args)
      if not config.tool('analysis').on_save then
        return
      end

      local p = project.of(args.buf)

      require('java-tools.tools.analysis.run').run(p.root, {
        scope = detect.module_of(p, vim.fs.normalize(args.file)),
        auto = true,
      })
    end,
  })
end

return M
