---@mod java-tools.tools.liquibase.actions.files changelog files

local changelog = require('java-tools.tools.liquibase.changelog')
local util = require('java-tools.core.util')

local M = {}

---@param desc string
---@return string
local function slug(desc)
  return (desc:lower():gsub('[^%w]+', '-'):gsub('^%-+', ''):gsub('%-+$', ''))
end

---Where the master changelog is, or where it should go.
---@param root string
---@return string path, boolean exists
function M.master_path(root)
  local m = changelog.master(root)

  if m then
    return m, true
  end

  local res = require('java-tools.core.project').source_dirs(root, 'resources')[1]
    or vim.fs.joinpath(root, 'src', 'main', 'resources')

  return vim.fs.joinpath(res, 'db', 'changelog', 'db.changelog-master.yaml'), false
end

---Lines that include `rel` in a master of format `fmt`.
local function include_lines(fmt, rel)
  if fmt == 'xml' then
    return { ('    <include file="%s" relativeToChangelogFile="true"/>'):format(rel) }
  end

  return { '  - include:', '      file: ' .. rel, '      relativeToChangelogFile: true' }
end

---Adds an include of `path` to the master changelog, creating the master when missing.
---@param root string
---@param path string
function M.add_include(root, path)
  local master, exists = M.master_path(root)
  local fmt = changelog.format(master)
  local dir = vim.fs.dirname(master)
  local rel = path:sub(1, #dir + 1) == dir .. '/' and path:sub(#dir + 2) or path

  local buf = vim.fn.bufnr(master)
  local lines

  if buf ~= -1 and vim.api.nvim_buf_is_loaded(buf) then
    lines = vim.api.nvim_buf_get_lines(buf, 0, -1, false)
  elseif exists then
    lines = util.lines(util.read_file(master) or '')
  else
    lines = fmt == 'xml'
        and vim.list_extend(
          vim.deepcopy(require('java-tools.tools.liquibase.actions.render').XML_HEADER),
          { '', '</databaseChangeLog>' }
        )
      or { 'databaseChangeLog:' }
  end

  if table.concat(lines, '\n'):find(rel, 1, true) then
    return
  end

  local add = include_lines(fmt, rel)

  if fmt == 'xml' then
    local close

    for i = #lines, 1, -1 do
      if lines[i]:find('</databaseChangeLog>', 1, true) then
        close = i
        break
      end
    end

    close = close or #lines + 1

    for k, l in ipairs(add) do
      table.insert(lines, close + k - 1, l)
    end
  else
    while #lines > 0 and lines[#lines] == '' do
      lines[#lines] = nil
    end

    vim.list_extend(lines, add)
  end

  if buf ~= -1 and vim.api.nvim_buf_is_loaded(buf) then
    vim.api.nvim_buf_set_lines(buf, 0, -1, false, lines)
    vim.api.nvim_buf_call(buf, function()
      vim.cmd('silent! write')
    end)
  else
    util.write_file(master, table.concat(lines, '\n') .. '\n')
  end
end

---Opens a new, unsaved changelog file. Writing it adds the include to the master.
---@param root string
---@param desc string
---@param lines string[]
---@param fmt 'yaml'|'xml'|'sql'
function M.open_new(root, desc, lines, fmt)
  local master = M.master_path(root)
  local ext = fmt == 'yaml' and 'yaml' or fmt
  local name = ('%s-%s.%s'):format(os.date('%Y%m%d%H%M%S'), slug(desc), ext)
  local path = vim.fs.joinpath(vim.fs.dirname(master), 'changes', name)
  vim.fn.mkdir(vim.fs.dirname(path), 'p')

  vim.cmd.edit(vim.fn.fnameescape(path))
  local buf = vim.api.nvim_get_current_buf()
  vim.api.nvim_buf_set_lines(buf, 0, -1, false, lines)

  vim.api.nvim_create_autocmd('BufWritePost', {
    buffer = buf,
    once = true,
    callback = function()
      M.add_include(root, path)
      require('java-tools.tools.liquibase.replay').clear()
      util.notify('Added ' .. name .. ' to the master changelog')
    end,
  })
end

---The format new changelogs use: the master's, YAML when there is none.
---@param root string
---@return 'yaml'|'xml'|'sql'
function M.format(root)
  local fmt = changelog.format((M.master_path(root)))

  if fmt == 'xml' or fmt == 'sql' then
    return fmt
  end

  return 'yaml'
end

---New changelog file with one empty change set.
---@param root string

return M
