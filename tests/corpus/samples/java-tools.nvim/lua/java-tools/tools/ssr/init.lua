---@mod java-tools.tools.ssr structural search and replace
---
---@brief [[
---Structural search and replace for Java. A template is Java code with
---variables in it, matched on tokens, so spacing, line breaks and comments never
---matter and brackets always balance:
---
--->
---  $x$.equals("")                        =>  $x$.isEmpty()
---  @Autowired $m:mods$ $T:type$ $f:ident$;  =>  private final $T$ $f$;
---  try { $body$ } catch ($E$ $e:ident$) { }
---<
---
---See |java-tools.tools.ssr.engine| for variables and constraints.
---
---A catalog of inspections comes built in: field injection to
---constructor injection, == on strings, Optional.get() without a check, empty
---catch blocks, JUnit 4 asserts to AssertJ, Optional, Map and boolean tidy-ups, Iterator
---loops to removeIf, new URL(spec) and calls that depend on the default charset.
---Fixes that need a type ask jdtls and a rule that needs a newer Java stays out
---on older projects. Your own templates are saved.
---
---Results open in a panel and the quickfix list. `r` in the panel replaces, after a
---diff preview. `x` leaves a match out.
---
---Actions (`:Java ssr {action}`), keys under the prefix:
---  search   S s   Search with a one-line template, or the selected code
---  replace  S r   Search and replace, one line each
---  edit     S e   Write a multi-line template with constraints, :w runs it
---  catalog  S c   Run a built-in or saved template
---  last     S l   Run the last template again
---  results  S p   The results panel of the last search
---  save     S w   Save the last template under a name
---  delete   S d   Delete a saved template
---  scope    S o   Default scope: file, package, module or project
---@brief ]]

local util = require('java-tools.core.util')

local M = {
  desc = 'Structural search and replace: Java templates, a catalog of fixes, previews',
}

local SCOPES = { 'file', 'package', 'module', 'project' }

---A floating input, like vim.ui.input.
local function prompt(opts, on_confirm)
  require('java-tools.core.ui').prompt(opts, on_confirm)
end

local function origin()
  local path = vim.api.nvim_buf_get_name(0)

  if path == '' or path:match('^%a+://') then
    path = vim.fs.joinpath(vim.fn.getcwd(), 'x.java')
  end

  return path
end

---Builds a job from a template and runs it.
---@param tpl java-tools.ssr.Saved
---@param opts? { replace_now?: boolean, scope?: string }
local function run_template(tpl, opts)
  opts = opts or {}
  local engine = require('java-tools.tools.ssr.engine')
  local ok, pattern = pcall(engine.parse, tpl.search, tpl.constraints)

  if not ok then
    util.error('Template: ' .. tostring(pattern))
    return
  end

  require('java-tools.tools.ssr.store').set_last(tpl)

  local path = origin()

  require('java-tools.tools.ssr.run').start {
    name = tpl.name or tpl.search:gsub('\n', ' '):sub(1, 50),
    rules = { { pattern = pattern, replace = tpl.replace } },
    scope = opts.scope or tpl.scope or require('java-tools.tools.ssr.store').scope(),
    origin = path,
    root = require('java-tools.core.jdtls').root(path),
    replace_now = opts.replace_now and tpl.replace ~= nil,
  }
end

---Runs a catalog entry.
---@param entry java-tools.ssr.Entry
local function run_entry(entry)
  local path = origin()
  local root = require('java-tools.core.jdtls').root(path)
  local java = require('java-tools.core.version').java(require('java-tools.core.project').get(root).java_version)
  local rules = require('java-tools.tools.ssr.catalog').rules(entry, java)

  require('java-tools.tools.ssr.run').start {
    name = entry.name,
    rules = rules,
    scope = require('java-tools.tools.ssr.store').scope(),
    sources = entry.scope,
    filter = entry.filter,
    post = entry.post,
    origin = path,
    root = root,
  }
end

---The code selected in visual mode, as a starting template.
local function selection(opts)
  if opts and opts.range and opts.range > 0 then
    local lines = vim.api.nvim_buf_get_lines(0, opts.line1 - 1, opts.line2, false)
    local indent = math.huge

    for _, l in ipairs(lines) do
      if l:match('%S') then
        indent = math.min(indent, #l:match('^%s*'))
      end
    end

    return table.concat(
      vim.tbl_map(function(l)
        return l:sub(indent == math.huge and 1 or indent + 1)
      end, lines),
      '\n'
    )
  end
end

M.actions = {
  search = {
    desc = 'Structural search with a one-line template, or the selected code',
    impl = function(args, opts)
      local initial = #args > 0 and table.concat(args, ' ') or selection(opts)

      if initial and initial:find('\n', 1, true) then
        require('java-tools.tools.ssr.editor').open({ search = initial }, run_template)
        return
      end

      if #args > 0 then
        return run_template { search = initial }
      end

      local last = require('java-tools.tools.ssr.store').read().last

      prompt({ prompt = 'Search template: ', default = initial or (last and last.search) or '' }, function(s)
        if s and s ~= '' then
          run_template { search = s }
        end
      end)
    end,
  },
  replace = {
    desc = 'Structural search and replace, one line each, with a preview',
    impl = function(_, opts)
      local last = require('java-tools.tools.ssr.store').read().last
      local initial = selection(opts)

      prompt({ prompt = 'Search template: ', default = initial or (last and last.search) or '' }, function(s)
        if not s or s == '' then
          return
        end

        prompt({ prompt = 'Replace with: ', default = (last and last.search == s and last.replace) or '' }, function(r)
          if r then
            run_template({ search = s, replace = r }, { replace_now = true })
          end
        end)
      end)
    end,
  },
  edit = {
    desc = 'Write a multi-line template with constraints. :w runs it',
    impl = function(_, opts)
      local store = require('java-tools.tools.ssr.store')
      local sel = selection(opts)
      local tpl = sel and { search = sel } or store.read().last or { search = '' }

      require('java-tools.tools.ssr.editor').open(tpl, function(t)
        run_template(t, { replace_now = t.replace ~= nil })
      end)
    end,
  },
  catalog = {
    desc = 'Run a built-in inspection or one of your saved templates',
    impl = function(args)
      local catalog = require('java-tools.tools.ssr.catalog')
      local store = require('java-tools.tools.ssr.store')

      if args[1] then
        local e = catalog.get(args[1])

        if e then
          return run_entry(e)
        end

        for _, t in ipairs(store.read().templates) do
          if t.name == args[1] then
            return run_template(t)
          end
        end

        return util.error('No template ' .. args[1])
      end

      local items = {}

      for _, e in ipairs(catalog.entries) do
        items[#items + 1] = { label = e.name, desc = e.desc, entry = e }
      end

      for _, t in ipairs(store.read().templates) do
        items[#items + 1] = { label = t.name, desc = 'saved: ' .. t.search:gsub('\n', ' '), saved = t }
      end

      vim.ui.select(items, {
        prompt = 'Structural search',
        format_item = function(i)
          return i.label .. '  ' .. i.desc
        end,
      }, function(i)
        if i and i.entry then
          run_entry(i.entry)
        elseif i then
          run_template(i.saved)
        end
      end)
    end,
    complete = function()
      local ids = vim.tbl_map(function(e)
        return e.id
      end, require('java-tools.tools.ssr.catalog').entries)

      for _, t in ipairs(require('java-tools.tools.ssr.store').read().templates) do
        ids[#ids + 1] = t.name
      end

      return ids
    end,
  },
  last = {
    desc = 'Run the last structural search again',
    impl = function()
      local last = require('java-tools.tools.ssr.store').read().last

      if not last then
        return util.notify('No structural search yet')
      end

      run_template(last)
    end,
  },
  results = {
    desc = 'Results panel of the last structural search',
    impl = function()
      require('java-tools.tools.ssr.run').panel()
    end,
  },
  save = {
    desc = 'Save the last template under a name',
    impl = function(args)
      local store = require('java-tools.tools.ssr.store')
      local last = store.read().last

      if not last then
        return util.notify('No structural search yet')
      end

      local function save(name)
        if name and name ~= '' then
          last.name = name
          store.save(last)
          util.notify('Saved template ' .. name)
        end
      end

      if args[1] then
        return save(table.concat(args, ' '))
      end

      prompt({ prompt = 'Template name: ' }, save)
    end,
  },
  delete = {
    desc = 'Delete a saved template',
    impl = function()
      local store = require('java-tools.tools.ssr.store')
      local templates = store.read().templates

      if #templates == 0 then
        return util.notify('No saved templates')
      end

      vim.ui.select(templates, {
        prompt = 'Delete template',
        format_item = function(t)
          return t.name .. '  ' .. t.search:gsub('\n', ' ')
        end,
      }, function(t)
        if t then
          store.delete(t.name)
          util.notify('Deleted template ' .. t.name)
        end
      end)
    end,
  },
  scope = {
    desc = 'Default scope of structural search: file, package, module or project',
    impl = function(args)
      local store = require('java-tools.tools.ssr.store')

      local function set(s)
        if s and vim.list_contains(SCOPES, s) then
          store.set_scope(s)
          util.notify('Structural search scope: ' .. s)
        end
      end

      if args[1] then
        return set(args[1])
      end

      vim.ui.select(SCOPES, { prompt = 'Scope (now ' .. store.scope() .. ')' }, set)
    end,
    complete = function()
      return SCOPES
    end,
  },
}

M.keys = {
  { 'Ss', 'search', mode = { 'n', 'x' } },
  { 'Sr', 'replace', mode = { 'n', 'x' } },
  { 'Se', 'edit', mode = { 'n', 'x' } },
  { 'Sc', 'catalog' },
  { 'Sl', 'last' },
  { 'Sp', 'results' },
  { 'Sw', 'save' },
  { 'Sd', 'delete' },
  { 'So', 'scope' },
}

return M
