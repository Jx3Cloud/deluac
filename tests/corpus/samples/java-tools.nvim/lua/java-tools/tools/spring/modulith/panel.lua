---@mod java-tools.tools.spring.modulith.panel module tree
---
---@brief [[
---A buffer with every application module: its API, named interfaces, internal
---types, the events it publishes and listens to, what it depends on and what breaks
---its boundaries. <CR> opens the line's type, `za` folds a module, `r` refreshes.
---@brief ]]

local events_mod = require('java-tools.tools.spring.modulith.events')
local inspect = require('java-tools.tools.spring.modulith.inspect')
local model_mod = require('java-tools.tools.spring.modulith.model')
local util = require('java-tools.core.util')

local M = {}

---@param base string
---@param ref java-tools.modulith.TypeRef
---@return string
local function short(base, ref)
  local _, rest = model_mod.split(base, ref.package)
  return (rest and rest ~= '') and (rest .. '.' .. ref.name) or ref.name
end

---Lines of the tree and what each line opens.
---@param root string
---@return string[] lines, table<integer, { path: string, row: integer, col: integer }> targets
function M.render(root)
  local model = require('java-tools.java.index').model(root)
  local structure = model_mod.of(model)

  if not structure then
    return { 'No @SpringBootApplication or @Modulithic class in this project.' }, {}
  end

  local lines, targets = {}, {}

  local function add(text, target)
    table.insert(lines, text)

    if target then
      targets[#lines] = target
    end
  end

  local deps = inspect.dependencies(root, structure)
  local sites = events_mod.sites(root, model)
  local index = require('java-tools.java.index').get(root)

  add(('Application modules of %s (%s)'):format(structure.base, structure.app.name), structure.app)
  add('<CR> open  za fold  r refresh  q close')

  for _, name in ipairs(structure.names) do
    local mod = structure.modules[name]
    local uses = vim.tbl_keys(deps[name] or {})
    table.sort(uses)

    add('')
    add(
      ('%s%s%s  · depends on: %s'):format(
        name,
        mod.display and (' "' .. mod.display .. '"') or '',
        mod.open and ' (open)' or '',
        #uses > 0 and table.concat(uses, ', ') or 'nothing'
      )
    )

    if mod.allowed then
      add('  allowed: ' .. (#mod.allowed > 0 and table.concat(mod.allowed, ', ') or 'nothing'))
    end

    add(('  API (%d)'):format(#mod.api))

    for _, ref in ipairs(mod.api) do
      add('    ' .. ref.name, ref)
    end

    local ifaces = vim.tbl_keys(mod.interfaces)
    table.sort(ifaces)

    if #ifaces > 0 then
      add('  Named interfaces')

      for _, iname in ipairs(ifaces) do
        local iface = mod.interfaces[iname]
        add(('    %s (%d)'):format(iname, #iface.types))

        for _, ref in ipairs(iface.types) do
          add('      ' .. short(structure.base, ref), ref)
        end
      end
    end

    add(('  Internal (%d)'):format(#mod.internal))

    for _, ref in ipairs(mod.internal) do
      add('    ' .. short(structure.base, ref), ref)
    end

    local own = vim.tbl_filter(function(s)
      return model_mod.split(structure.base, (index.files[s.path] and index.files[s.path].file.package)) == name
    end, sites)

    if #own > 0 then
      add('  Events')

      for _, s in ipairs(own) do
        local other = events_mod.of(sites, s.event, s.kind == 'publish' and 'listen' or 'publish')
        local names = vim.tbl_map(function(o)
          return o.where
        end, other)

        add(
          ('    %s %s %s %s'):format(
            s.kind == 'publish' and 'publishes' or 'listens to',
            s.event,
            s.kind == 'publish' and '→' or '←',
            #names > 0 and table.concat(names, ', ') or 'nobody'
          ),
          s
        )
      end
    end

    local problems = {}

    for path, entry in pairs(index.files) do
      if model_mod.split(structure.base, entry.file.package) == name then
        local file_lines = util.lines(util.file_text(path) or '')

        for _, d in ipairs(inspect.file(root, structure, entry.file, path, file_lines)) do
          table.insert(problems, { path = path, row = d.row, col = d.col, message = d.message })
        end
      end
    end

    if #problems > 0 then
      add(('  Problems (%d)'):format(#problems))

      for _, p in ipairs(problems) do
        add(('    %s:%d  %s'):format(vim.fs.basename(p.path), p.row + 1, p.message), p)
      end
    end
  end

  return lines, targets
end

---Opens or refreshes the panel.
---@param root string
function M.open(root)
  require('java-tools.java.index').ready(root, function()
    local lines, targets = M.render(root)
    local buf =
      util.scratch('java-tools://modulith', lines, { split = 'botright vnew', filetype = 'java-tools-modulith' })
    local win = vim.api.nvim_get_current_win()

    vim.wo[win].foldmethod = 'indent'
    vim.wo[win].foldlevel = 1
    vim.bo[buf].shiftwidth = 2

    vim.keymap.set('n', '<CR>', function()
      local t = targets[vim.api.nvim_win_get_cursor(0)[1]]

      if t then
        vim.cmd.wincmd('p')
        util.jump(t.path, t.row, t.col)
      end
    end, { buffer = buf, desc = 'Open' })

    vim.keymap.set('n', 'r', function()
      vim.cmd.close()
      M.open(root)
    end, { buffer = buf, desc = 'Refresh' })
  end)
end

return M
