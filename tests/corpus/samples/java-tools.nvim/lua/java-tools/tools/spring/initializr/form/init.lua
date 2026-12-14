---@mod java-tools.tools.spring.initializr.form the Initializr screen
---
---@brief [[
---A full-screen form in its own tab, driven by keys:
---
---  j k              move           ]] [[  next / previous category
---  <CR>             change the field, or toggle the dependency
---  <Space>          toggle the dependency under the cursor
---  /                filter dependencies (name, id, description)
---  <BS>             clear the filter
---  s                show only the selected dependencies, or all again
---  K                full description of the dependency
---  gs  or  <C-s>    generate
---  q                close
---
---Dependencies that don't fit the chosen Spring Boot version are hidden.
---@brief ]]

local util = require('java-tools.core.util')
local edit = require('java-tools.tools.spring.initializr.form.edit')
local filter = require('java-tools.tools.spring.initializr.form.filter')
local render = require('java-tools.tools.spring.initializr.form.render')

local M = {}

---@class java-tools.initializr.State
---@field meta table
---@field req java-tools.initializr.Request
---@field filter string
---@field name_width? integer Width of the longest dependency name.
---@field only_selected boolean
---@field rows table<integer, { kind: 'field'|'dep'|'group', key?: string, dep?: table, group?: string }>
---@field buf integer
---@field win integer
---@field mode 'new'|'add'
---@field on_generate fun(state: java-tools.initializr.State)
---@field name_touched boolean
---@field package_touched boolean

---@param s java-tools.initializr.State
local function details(s)
  local row = s.rows[vim.api.nvim_win_get_cursor(s.win)[1]]

  if not (row and row.kind == 'dep') then
    return
  end

  local d = row.dep
  local lines = { '# ' .. d.name, '', '`' .. d.id .. '`', '', d.description or '' }

  if d.versionRange then
    vim.list_extend(lines, { '', 'Spring Boot ' .. d.versionRange })
  end

  for _, l in ipairs(d._links and d._links.reference and { d._links.reference } or {}) do
    if l.href then
      vim.list_extend(lines, { '', 'Reference: ' .. l.href })
    end
  end

  vim.lsp.util.open_floating_preview(lines, 'markdown', { border = 'rounded', max_width = 80 })
end

---Opens the form.
---@param meta table Initializr metadata
---The newest Java version Initializr offers that is installed here, so the project runs at
---once. Nil when none of them is.
---@param meta table Initializr metadata.
---@return string|nil
function M.java_default(meta)
  local runtimes = require('java-tools.core.runtimes')
  local best

  for _, v in ipairs(meta.javaVersion.values) do
    local major = tonumber(v.id)

    if major and runtimes.jdk(major) and (not best or major > tonumber(best)) then
      best = v.id
    end
  end

  return best
end

---@param opts { mode: 'new'|'add', req?: table, on_generate: fun(state: java-tools.initializr.State) }
function M.open(meta, opts)
  local req = {
    type = 'maven-project',
    bootVersion = meta.bootVersion.default,
    javaVersion = meta.javaVersion.default,
    packaging = meta.packaging.default,
    groupId = meta.groupId.default or 'com.example',
    artifactId = meta.artifactId.default or 'demo',
    name = meta.name.default or 'demo',
    description = meta.description.default or 'Demo project for Spring Boot',
    packageName = meta.packageName.default or 'com.example.demo',
    version = meta.version.default or '0.0.1-SNAPSHOT',
    dependencies = {},
  }

  req.javaVersion = M.java_default(meta) or req.javaVersion

  req = vim.tbl_extend('force', req, opts.req or {})

  vim.cmd('tabnew')
  local buf = vim.api.nvim_get_current_buf()
  vim.bo[buf].buftype = 'nofile'
  vim.bo[buf].bufhidden = 'wipe'
  vim.bo[buf].swapfile = false
  vim.bo[buf].filetype = 'java-tools-initializr'
  pcall(vim.api.nvim_buf_set_name, buf, 'java-tools://initializr')

  local win = vim.api.nvim_get_current_win()

  for opt, value in pairs {
    number = false,
    relativenumber = false,
    signcolumn = 'no',
    wrap = false,
    cursorline = true,
  } do
    vim.wo[win][opt] = value
  end

  ---@type java-tools.initializr.State
  local s = {
    meta = meta,
    req = req,
    filter = '',
    only_selected = false,
    rows = {},
    buf = buf,
    win = win,
    mode = opts.mode,
    on_generate = opts.on_generate,
    name_touched = false,
    package_touched = false,
  }

  render.render(s)
  vim.api.nvim_win_set_cursor(win, { 4, 0 })

  local function map(lhs, fn, desc)
    vim.keymap.set('n', lhs, fn, { buffer = buf, nowait = true, desc = desc })
  end

  local function current()
    return s.rows[vim.api.nvim_win_get_cursor(win)[1]]
  end

  local function activate()
    local row = current()

    if not row then
      return
    end

    if row.kind == 'field' then
      edit.edit_field(s, row.key)
    elseif row.kind == 'dep' then
      render.toggle(s, row.dep)
    end
  end

  map('<CR>', activate, 'Change or toggle')
  map('<2-LeftMouse>', activate, 'Change or toggle')
  map('<Space>', function()
    local row = current()

    if row and row.kind == 'dep' then
      render.toggle(s, row.dep)
      vim.cmd('normal! j')
    end
  end, 'Toggle dependency')
  map('/', function()
    require('java-tools.core.ui').prompt({ prompt = 'Filter dependencies: ' }, function(v)
      if v then
        s.filter = v
        render.render(s)

        -- Land on the best match, the topmost one on a tie.
        local best, best_score

        for row, r in pairs(s.rows) do
          if r.kind == 'dep' then
            local sc = filter.score(r.dep, v)

            if not best or sc > best_score or (sc == best_score and row < best) then
              best, best_score = row, sc
            end
          end
        end

        if best then
          vim.api.nvim_win_set_cursor(win, { best, 0 })
        end
      end
    end)
  end, 'Filter')
  map('<BS>', function()
    s.filter = ''
    render.render(s)
  end, 'Clear filter')
  map('s', function()
    s.only_selected = not s.only_selected
    render.render(s)
  end, 'Selected only')
  map('K', function()
    details(s)
  end, 'Details')
  map(']]', function()
    local cur = vim.api.nvim_win_get_cursor(win)[1]

    for row = cur + 1, vim.api.nvim_buf_line_count(buf) do
      if s.rows[row] and s.rows[row].kind == 'group' then
        return vim.api.nvim_win_set_cursor(win, { row, 0 })
      end
    end
  end, 'Next category')
  map('[[', function()
    local cur = vim.api.nvim_win_get_cursor(win)[1]

    for row = cur - 1, 1, -1 do
      if s.rows[row] and s.rows[row].kind == 'group' then
        return vim.api.nvim_win_set_cursor(win, { row, 0 })
      end
    end
  end, 'Previous category')

  local function generate()
    s.on_generate(s)
  end

  map('gs', generate, 'Generate')
  map('<C-s>', generate, 'Generate')
  map('q', function()
    vim.cmd('tabclose')
  end, 'Close')
  map('?', function()
    util.notify(table.concat({
      'j k        move',
      ']] [[      next / previous category',
      '<CR>       change field / toggle',
      '<Space>    toggle dependency',
      '/          filter',
      '<BS>       clear filter',
      's          selected only',
      'K          details',
      'gs <C-s>   generate',
      'q          close',
    }, '\n'))
  end, 'Keys')

  return s
end

return M
