---@mod java-tools.tools.spring.actions.config Spring configuration
---
---@brief [[
---The configuration files, the active profiles and the port the app listens on.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

local function rel(root, path)
  return path:sub(#root + 2)
end

---Profiles from application-{profile}.properties/yml files.
---@param root string
---@return string[]
function M.profiles(root)
  local found = {}

  for _, dir in ipairs(require('java-tools.core.project').source_dirs(root, 'resources')) do
    for name in vim.fs.dir(dir) do
      local p = name:match('^application%-(.+)%.properties$') or name:match('^application%-(.+)%.ya?ml$')

      if p then
        found[p] = true
      end
    end
  end

  local list = vim.tbl_keys(found)
  table.sort(list)

  return list
end

---Config files of the project, the active profile's first.
---@param root string
---@return string[]
function M.config_files(root)
  local files = {}
  local active = vim.env.SPRING_PROFILES_ACTIVE or ''

  for _, dir in ipairs(require('java-tools.core.project').source_dirs(root, 'resources')) do
    for name in vim.fs.dir(dir) do
      if
        name:match('^application.*%.properties$')
        or name:match('^application.*%.ya?ml$')
        or name:match('^bootstrap')
      then
        files[#files + 1] = vim.fs.joinpath(dir, name)
      end
    end
  end

  table.sort(files, function(a, b)
    local pa = active ~= '' and a:find('-' .. active, 1, true) and 0 or 1
    local pb = active ~= '' and b:find('-' .. active, 1, true) and 0 or 1

    if pa ~= pb then
      return pa < pb
    end

    return a < b
  end)

  return files
end

---Opens one of the config files.
---@param root string
function M.config(root)
  local files = M.config_files(root)

  if #files == 0 then
    util.warn('No application.properties or application.yml found')
    return
  end

  if #files == 1 then
    vim.cmd.edit(vim.fn.fnameescape(files[1]))
    return
  end

  vim.ui.select(files, {
    prompt = 'Config file',
    format_item = function(f)
      return rel(root, f)
    end,
  }, function(f)
    if f then
      vim.cmd.edit(vim.fn.fnameescape(f))
    end
  end)
end

---Sets the active profiles for what Neovim starts next: runs, tests and terminals
---inherit SPRING_PROFILES_ACTIVE.
---@param root string
---@param name? string
function M.profile(root, name)
  local function set(p)
    if p == 'none' or p == '' then
      vim.env.SPRING_PROFILES_ACTIVE = nil
      util.notify('No active Spring profile')
    else
      vim.env.SPRING_PROFILES_ACTIVE = p
      util.notify('Active Spring profiles: ' .. p)
    end

    vim.cmd.redrawstatus { bang = true }
  end

  if name then
    set(name)
    return
  end

  local list = M.profiles(root)
  table.insert(list, 1, 'none')
  table.insert(list, 'type several, comma separated')

  vim.ui.select(
    list,
    { prompt = 'Active profile (now: ' .. (vim.env.SPRING_PROFILES_ACTIVE or 'none') .. ')' },
    function(p)
      if p == 'type several, comma separated' then
        require('java-tools.core.ui').prompt(
          { prompt = 'Profiles: ', default = vim.env.SPRING_PROFILES_ACTIVE },
          function(v)
            if v then
              set(v)
            end
          end
        )
      elseif p then
        set(p)
      end
    end
  )
end

---The port the app listens on, from server.port.
---@param root string
---@return string
function M.port(root)
  local p = require('java-tools.tools.flyway.schema').app_property(root, 'server.port') or '8080'
  return p:match('%${[^:]+:(%d+)}') or p:match('^%d+$') or '8080'
end

return M
