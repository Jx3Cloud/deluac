---@mod java-tools.tools.run.actions.pick choosing what to run
---
---@brief [[
---Finds the root of the current project, lists the run configurations and the main classes
---jdtls knows, and lets the user pick one.
---@brief ]]

local async = require('java-tools.core.async')
local configs = require('java-tools.tools.run.configs')
local jdtls = require('java-tools.core.jdtls')
local util = require('java-tools.core.util')

local M = {}

local imported = {} ---@type table<string, boolean>

---Root of the current project, importing .idea configs on first use.
---@return string
function M.root()
  local client = jdtls.client()
  local r = client and client.root_dir or jdtls.root(vim.api.nvim_buf_get_name(0))

  if not imported[r] then
    imported[r] = true
    local n = configs.import(r)

    if n > 0 then
      util.notify(('Imported %d run configuration%s from .idea'):format(n, n == 1 and '' or 's'))
    end
  end

  return r
end

---Main classes from jdtls, the one in the current buffer first, then main sources before
---test sources. Empty when jdtls is not up. Must run inside async.run.
---@return { mainClass: string, projectName: string, filePath?: string }[]
function M.mains()
  local client = jdtls.client()

  if not client then
    return {}
  end

  local current = vim.api.nvim_buf_get_name(0)
  local err, res = async.command(client, 'vscode.java.resolveMainClass', {}, jdtls.client_buf(client))
  local list = (not err and res) or {}

  local function rank(m)
    local path = m.filePath or ''

    if path ~= '' and vim.fs.normalize(path) == vim.fs.normalize(current) then
      return 0
    end

    return path:find('/src/test/', 1, true) and 2 or 1
  end

  table.sort(list, function(a, b)
    local ra, rb = rank(a), rank(b)

    if ra ~= rb then
      return ra < rb
    end

    return a.mainClass < b.mainClass
  end)

  return list
end

---Whether a main class is a Spring Boot app.
---@param main string
---@param r string
local function is_boot(main, r)
  local project = require('java-tools.core.project').get(r)
  return project.uses.spring_boot and main:match('Application$') ~= nil
end

---A config for a main class.
---@param m { mainClass: string, projectName: string }
---@param r string
---@return java-tools.run.Config
function M.from_main(m, r)
  return {
    name = m.mainClass:match('([^.]+)$'),
    type = is_boot(m.mainClass, r) and 'spring-boot' or 'application',
    main = m.mainClass,
    project = m.projectName,
    build_before = true,
  }
end

---Picks a config or main class. Must run inside async.run.
---@param prompt string
---@param name? string
---@return java-tools.run.Config|nil
function M.pick(prompt, name)
  local r = M.root()
  local data = configs.load(r)

  if name and name ~= '' then
    local c = configs.get(r, name)

    if not c then
      util.warn('No run configuration ' .. name)
    end

    return c
  end

  local items = {}
  local have = {}

  -- The last one first, so <CR> reruns it.
  local list = vim.deepcopy(data.configs)
  table.sort(list, function(a, b)
    if a.name == data.last then
      return true
    elseif b.name == data.last then
      return false
    end

    return a.name < b.name
  end)

  for _, c in ipairs(list) do
    have[c.main or ''] = true
    table.insert(items, { label = c.name, kind = c.type, cfg = c })
  end

  for _, m in ipairs(M.mains()) do
    if not have[m.mainClass] then
      table.insert(items, { label = m.mainClass, kind = 'main class', cfg = M.from_main(m, r), new = true })
    end
  end

  if #items == 0 then
    util.warn('No run configuration or main class found. jdtls may still be importing.')
    return nil
  end

  local item = require('java-tools.core.ui').pick_one(items, prompt, function(i)
    return ('%-36s %s'):format(i.label, i.kind)
  end, true)

  if not item then
    return nil
  end

  if item.new then
    configs.put(r, item.cfg)
  end

  return item.cfg
end

return M
