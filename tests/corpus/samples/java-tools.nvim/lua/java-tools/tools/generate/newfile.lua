---@mod java-tools.tools.generate.newfile new Java files
---
---@brief [[
---Creates a class, interface, record, Spring component, entity or test in the right
---folder with the right package, then opens it.
---@brief ]]

local async = require('java-tools.core.async')
local project = require('java-tools.core.project')
local templates = require('java-tools.tools.generate.templates')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

---Package and source root of the current buffer, if it is a Java source.
---@param buf integer
---@return string pkg, string|nil source_root
local function current(buf)
  local path = vim.api.nvim_buf_get_name(buf)
  local pkg, root = templates.package_of_path(path)

  if pkg then
    return pkg, root
  end

  local text = util.buf_text(buf)

  return text:match('package%s+([%w_.]+)%s*;') or '', nil
end

---Source roots to offer, the one of the current file first.
---@param root string
---@param prefer string|nil
---@param test boolean
---@return string[]
local function roots(root, prefer, test)
  local list = {}
  local main = project.source_dirs(root, 'main')
  local tests = project.source_dirs(root, 'test')

  for _, d in ipairs(test and tests or main) do
    table.insert(list, d)
  end

  for _, d in ipairs(test and main or tests) do
    table.insert(list, d)
  end

  if prefer then
    -- A test goes next to the main root of the same module.
    if test then
      prefer = prefer:gsub('/src/main/java$', '/src/test/java')
    end

    for i, d in ipairs(list) do
      if d == prefer then
        table.remove(list, i)
        table.insert(list, 1, d)
        break
      end
    end
  end

  if #list == 0 then
    table.insert(list, vim.fs.joinpath(root, test and 'src/test/java' or 'src/main/java'))
  end

  return list
end

---Creates a new file of `kind`, asking for what it needs.
---@param kind string|nil Picks one when nil.
---@param name string|nil Asks when nil.
function M.create(kind, name)
  local buf = vim.api.nvim_get_current_buf()

  async.run(function()
    kind = kind or ui.pick_one(templates.ORDER, 'New Java file', function(k)
      return k
    end)

    if not kind then
      return
    end

    if not templates.kinds[kind] then
      util.error('Unknown kind ' .. kind .. '. One of: ' .. table.concat(templates.ORDER, ', '))
      return
    end

    local pkg, src_root = current(buf)
    local path = vim.api.nvim_buf_get_name(buf)
    local facts = project.of(buf)
    local root = facts.root
    local test = kind == 'test'
    local subject, subject_kind, text

    if test then
      subject = vim.fn.fnamemodify(path, ':t:r')
      text = util.buf_text(buf)
      subject_kind = templates.subject_kind(text)
    end

    local default = test and subject ~= '' and (subject .. 'Test') or nil

    name = name or ui.input('New ' .. kind .. ' (Name, .sub.Name or com.acme.Name)', default)

    if not name then
      return
    end

    local p, cls = templates.parse_name(name, pkg)

    if not p or not cls then
      util.error('Not a valid Java name: ' .. name)
      return
    end

    local choices = roots(root, src_root, test)
    local dest_root = choices[1]

    if #choices > 1 and not src_root then
      dest_root = ui.pick_one(choices, 'Source folder', function(d)
        return vim.fn.fnamemodify(d, ':.')
      end)

      if not dest_root then
        return
      end
    end

    local file = templates.path_for(dest_root, p, cls)

    if util.exists(file) then
      util.warn(vim.fn.fnamemodify(file, ':.') .. ' already exists')
      vim.cmd.edit(vim.fn.fnameescape(file))
      return
    end

    local boot_major = facts.versions.boot
    local deps = subject_kind == 'service' and templates.constructor_deps(text, subject, { pkg = p, root = root })
    local lines = templates.render(kind, {
      pkg = p,
      cls = cls,
      root = root,
      lombok = facts.uses.lombok,
      persistence = facts.versions.jakarta and 'jakarta' or 'javax',
      subject = test and subject ~= '' and subject or nil,
      subject_kind = subject_kind,
      deps = deps or nil,
      junit4 = require('java-tools.tools.test.libs').flavour(facts) == 'junit4',
      boot_major = boot_major,
    })

    util.write_file(file, table.concat(lines, '\n') .. '\n')
    vim.cmd.edit(vim.fn.fnameescape(file))

    -- Put the cursor inside the body.
    for i = #lines, 1, -1 do
      if lines[i]:match('^}') then
        pcall(vim.api.nvim_win_set_cursor, 0, { math.max(i - 1, 1), 0 })
        break
      end
    end
  end)
end

return M
