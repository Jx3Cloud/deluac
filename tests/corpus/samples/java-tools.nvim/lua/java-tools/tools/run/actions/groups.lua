---@mod java-tools.tools.run.actions.groups group actions
---
---@brief [[
---The `:Java run group` actions: start, stop and edit a group of services, and the pickers
---that choose one or create a new one.
---@brief ]]

local async = require('java-tools.core.async')
local root = require('java-tools.tools.run.actions.pick').root
local util = require('java-tools.core.util')

local M = {}

---The workspace folder groups are saved in, and its services by name.
---@return string, table<string, java-tools.cloud.Service>, java-tools.cloud.Service[]
local function workspace()
  local ws = require('java-tools.tools.spring.cloud.workspace').get(root())

  return ws.parent, ws.by_name, ws.services
end

---Opens a group in an editable buffer. `:w` saves it.
---@param group java-tools.run.Group
---@param where string
---@param known table<string, java-tools.cloud.Service>
local function edit_group(group, where, known)
  local groups = require('java-tools.tools.run.groups')
  local old = group.name
  local buf = vim.api.nvim_create_buf(false, true)
  vim.bo[buf].buftype = 'acwrite'
  vim.bo[buf].bufhidden = 'wipe'
  vim.bo[buf].filetype = 'yaml'
  pcall(vim.api.nvim_buf_set_name, buf, 'java-tools://run-group/' .. group.name)
  vim.api.nvim_buf_set_lines(buf, 0, -1, false, groups.to_lines(group))
  vim.bo[buf].modified = false

  vim.api.nvim_create_autocmd('BufWriteCmd', {
    buffer = buf,
    callback = function()
      local new, err = groups.from_lines(vim.api.nvim_buf_get_lines(buf, 0, -1, false), known)

      if not new then
        util.error(err)
        return
      end

      groups.put(where, new, old)
      old = new.name
      vim.bo[buf].modified = false
      util.notify('Saved group ' .. new.name)
    end,
  })

  vim.cmd('botright split')
  vim.api.nvim_win_set_buf(0, buf)
  vim.api.nvim_win_set_height(0, math.min(30, #groups.to_lines(group) + 2))
  vim.keymap.set('n', 'q', '<cmd>close<cr>', { buffer = buf, nowait = true })
end

---Asks for the services and name of a new group, and saves it. Must run inside async.run.
---@return java-tools.run.Group|nil
local function new_group()
  local ui = require('java-tools.core.ui')
  local where, _, services = workspace()

  if #services == 0 then
    util.warn('No Spring Boot service found here')
    return nil
  end

  local picked = ui.pick_many(services, 'Services of the group', function(svc)
    return ('%-24s :%d'):format(svc.name, svc.port)
  end)

  if not picked or #picked == 0 then
    return nil
  end

  local name = ui.input('Group name', vim.fs.basename(where))

  if not name then
    return nil
  end

  ---@type java-tools.run.Group
  local group = {
    name = name,
    compose = {},
    members = vim.tbl_map(function(svc)
      return { name = svc.name, dir = svc.dir, root = svc.root }
    end, picked),
  }

  require('java-tools.tools.run.groups').put(where, group)

  return group
end

---Picks a group, or offers a new one. Must run inside async.run.
---@param prompt string
---@param name? string
---@return java-tools.run.Group|nil, string where
local function pick_group(prompt, name)
  local groups = require('java-tools.tools.run.groups')
  local where = workspace()

  if name and name ~= '' then
    local g = groups.get(where, name)

    if not g then
      util.warn('No group ' .. name)
    end

    return g, where
  end

  local items = vim.list_extend({}, groups.list(where))
  table.insert(items, { name = 'New group...', new = true })

  local item = require('java-tools.core.ui').pick_one(items, prompt, function(g)
    return g.new and g.name
      or ('%-20s %s'):format(
        g.name,
        table.concat(
          vim.tbl_map(function(m)
            return m.name
          end, g.members),
          ', '
        )
      )
  end, true)

  if item and item.new then
    return new_group(), where
  end

  return item, where
end

---@return string[]
function M.group_names()
  local where = workspace()

  return vim.tbl_map(function(g)
    return g.name
  end, require('java-tools.tools.run.groups').list(where))
end

function M.group(args)
  async.run(function()
    local group, where = pick_group('Start group', args[1])

    if group then
      require('java-tools.tools.run.groups').start(where, group)
    end
  end)
end

function M.group_stop(args)
  async.run(function()
    local group = pick_group('Stop group', args[1])

    if group then
      require('java-tools.tools.run.groups').stop(group.name)
    end
  end)
end

function M.group_edit(args)
  async.run(function()
    local group, where = pick_group('Edit group', args[1])

    if group then
      local _, known = workspace()

      vim.schedule(function()
        edit_group(group, where, known)
      end)
    end
  end)
end

return M
