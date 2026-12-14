---@mod java-tools.commands the :Java command, <Plug> maps and keys
---
---@brief [[
---`:Java` with no argument opens a picker of every action of every tool.
---`:Java {tool} {action} {args}` runs one, like `:Java test nearest` or
---`:Java maven add spring-boot-starter-web`. `:Java {tool}` alone runs the tool's
---default action when it has one, else picks among its actions.
---
---Core actions sit at the top level: `:Java install`, `:Java restart`, ...
---
---Each action also has a <Plug> mapping, `<Plug>(java-{tool}-{action})`, and tools
---bind keys to theirs under `keymaps.prefix` (`<leader>j` by default) in Java
---buffers. Press the prefix with which-key to see them, or `:Java keys`.
---@brief ]]

local tools = require('java-tools.core.tools')
local util = require('java-tools.core.util')
local keys = require('java-tools.core.commands.keys')

local M = {}

---Actions that belong to no tool.
---@type table<string, java-tools.Action>
M.core = require('java-tools.core.commands.core')

---Every action as `{ id, tool, name, action }`, core first.
---@return { id: string, tool: string|nil, name: string, action: java-tools.Action }[]
function M.actions()
  local list = {}

  for name, action in pairs(M.core) do
    table.insert(list, { id = name, name = name, action = action })
  end

  for _, tool in ipairs(tools.all()) do
    for name, action in pairs(tool.actions or {}) do
      table.insert(list, { id = tool.name .. ' ' .. name, tool = tool.name, name = name, action = action })
    end
  end

  table.sort(list, function(a, b)
    return a.id < b.id
  end)

  return list
end

---@param tool string|nil
---@param name string
---@return java-tools.Action|nil
function M.find(tool, name)
  if not tool then
    return M.core[name]
  end

  local t = tools.get(tool)

  return t and t.actions and t.actions[name]
end

---@param action java-tools.Action
---@param args string[]
---@param opts? table
local function call(action, args, opts)
  opts = opts or { range = 0 }
  local ok, err = xpcall(action.impl, debug.traceback, args, opts)

  if not ok then
    util.error(tostring(err))
  end
end

---Opens the picker of every action.
function M.pick()
  local list = M.actions()
  local width = 0

  for _, a in ipairs(list) do
    width = math.max(width, #a.id)
  end

  vim.ui.select(list, {
    prompt = 'Java',
    format_item = function(a)
      return a.id .. string.rep(' ', width - #a.id + 2) .. a.action.desc
    end,
  }, function(a)
    if a then
      call(a.action, {})
    end
  end)
end

---Runs `:Java ...`.
---@param opts vim.api.keyset.create_user_command.command_args
function M.run(opts)
  local args = opts.fargs

  if #args == 0 then
    M.pick()
    return
  end

  local opt = { range = opts.range, line1 = opts.line1, line2 = opts.line2, bang = opts.bang }
  local core = M.core[args[1]]

  if core then
    call(core, vim.list_slice(args, 2), opt)
    return
  end

  local tool = tools.get(args[1])

  if not tool then
    util.error('Unknown subcommand or tool: ' .. args[1])
    return
  end

  local default = not args[2] and tool.default and (tool.actions or {})[tool.default]

  if default then
    call(default, {}, opt)
    return
  end

  if not args[2] then
    local names = vim.tbl_keys(tool.actions or {})
    table.sort(names)

    vim.ui.select(names, {
      prompt = tool.name,
      format_item = function(n)
        return n .. '  ' .. tool.actions[n].desc
      end,
    }, function(n)
      if n then
        call(tool.actions[n], {}, opt)
      end
    end)

    return
  end

  local action = (tool.actions or {})[args[2]]

  if not action then
    util.error(('Tool %s has no action %s'):format(tool.name, args[2]))
    return
  end

  call(action, vim.list_slice(args, 3), opt)
end

---Completion for `:Java`.
---@param arg_lead string
---@param cmdline string
---@return string[]
function M.complete(arg_lead, cmdline)
  local words = vim.split(cmdline:gsub('^%S+%s*', ''), '%s+', { trimempty = false })
  local n = #words

  local function filter(list)
    return vim.tbl_filter(function(s)
      return vim.startswith(s, arg_lead)
    end, list)
  end

  if n <= 1 then
    local names = vim.tbl_keys(M.core)

    for _, tool in ipairs(tools.all()) do
      if tool.actions and next(tool.actions) then
        table.insert(names, tool.name)
      end
    end

    table.sort(names)

    return filter(names)
  end

  local core = M.core[words[1]]

  if core then
    return core.complete and filter(core.complete(arg_lead, vim.list_slice(words, 2))) or {}
  end

  local tool = tools.get(words[1])

  if not tool or not tool.actions then
    return {}
  end

  if n == 2 then
    local names = vim.tbl_keys(tool.actions)
    table.sort(names)
    return filter(names)
  end

  local action = tool.actions[words[2]]

  if action and action.complete then
    local ok, res = pcall(action.complete, arg_lead, vim.list_slice(words, 3))
    return ok and filter(res or {}) or {}
  end

  return {}
end

---Defines a <Plug> mapping for every action.
function M.define_plugs()
  for _, a in ipairs(M.actions()) do
    local action = a.action

    vim.keymap.set({ 'n', 'x' }, keys.plug(a.tool, a.name), function()
      local mode = vim.api.nvim_get_mode().mode
      local opts = { range = 0 }

      if mode:match('^[vV\22]') then
        local l1, l2 = vim.fn.line('v'), vim.fn.line('.')
        opts = { range = 2, line1 = math.min(l1, l2), line2 = math.max(l1, l2) }
      end

      call(action, {}, opts)
    end, { desc = 'Java: ' .. action.desc })
  end
end

M.key_list = keys.key_list
M.GROUPS = keys.GROUPS
M.set_keys = keys.set_keys

return M
