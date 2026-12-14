---@mod java-tools.commands.keys <Plug> names, key lists and which-key groups
---
---@brief [[
---Works out the keys every tool asks for, with overrides from `keymaps` applied, names
---the <Plug> mapping of an action, labels the key groups for which-key and sets the keys
---on Java buffers.
---@brief ]]

local config = require('java-tools.config.internal')
local tools = require('java-tools.core.tools')

local M = {}

---@param tool string|nil
---@param name string
---@return string
function M.plug(tool, name)
  return ('<Plug>(java-%s%s)'):format(tool and (tool .. '-') or '', name)
end

---Keys every tool asks for, with overrides from the config applied.
---@return { lhs: string, id: string, desc: string, rhs: string, mode: string|string[], ft: string[] }[]
function M.key_list()
  local keymaps = config.keymaps

  if not keymaps then
    return {}
  end

  local prefix = keymaps.prefix or '<leader>j'
  local list = {}

  for _, tool in ipairs(tools.all()) do
    local keyed = {}

    for _, key in ipairs(tool.keys or {}) do
      local action = tool.actions and tool.actions[key[2]]

      if action then
        local id = tool.name .. '.' .. key[2]
        local lhs = keymaps[id]
        keyed[key[2]] = true

        if lhs ~= false then
          table.insert(list, {
            lhs = lhs or (key.absolute and key[1] or (prefix .. key[1])),
            id = id,
            desc = action.desc,
            rhs = M.plug(tool.name, key[2]),
            mode = key.mode or 'n',
            ft = key.ft or action.ft or { 'java' },
          })
        end
      end
    end

    -- An action without a key of its own gets one when the config names it.
    for name, action in pairs(tool.actions or {}) do
      local lhs = keymaps[tool.name .. '.' .. name]

      if not keyed[name] and type(lhs) == 'string' then
        table.insert(list, {
          lhs = lhs,
          id = tool.name .. '.' .. name,
          desc = action.desc,
          rhs = M.plug(tool.name, name),
          mode = 'n',
          ft = action.ft or { 'java' },
        })
      end
    end
  end

  table.sort(list, function(a, b)
    return a.lhs < b.lhs
  end)

  return list
end

---Names of the key groups, by the first key after the prefix. which-key shows them.
M.GROUPS = {
  A = 'Security',
  a = 'Analysis',
  b = 'Spring Boot',
  c = 'Spring Cloud',
  C = 'Concurrency',
  d = 'Debug',
  D = 'Docker',
  E = 'Entity designer',
  f = 'Format',
  g = 'Generate',
  h = 'Thymeleaf',
  H = 'HTTP requests',
  i = 'Imports',
  k = 'JDK',
  l = 'Lombok',
  L = 'Logging',
  m = 'Maven/Gradle',
  M = 'Modulith',
  n = 'New project',
  o = 'OpenAPI',
  O = 'AOP',
  p = 'JPA',
  q = 'Database',
  r = 'Refactor',
  s = 'Search',
  S = 'Structural search',
  t = 'Test',
  T = 'Testcontainers',
  u = 'Upgrade with OpenRewrite',
  v = 'UI decorations',
  w = 'Flyway',
  W = 'Liquibase',
  x = 'Run and apps',
  y = 'Modern Java',
}

local groups_added = false

local function add_groups()
  if groups_added or not config.keymaps then
    return
  end

  groups_added = true
  local ok, wk = pcall(require, 'which-key')

  if not ok or not wk.add then
    return
  end

  local prefix = config.keymaps.prefix or '<leader>j'
  local spec = { { prefix, group = 'Java' } }

  for key, name in pairs(M.GROUPS) do
    table.insert(spec, { prefix .. key, group = name })
  end

  pcall(wk.add, spec)
end

---Sets the buffer keys that apply to `buf`'s filetype.
---@param buf integer
function M.set_keys(buf)
  add_groups()
  local ft = vim.bo[buf].filetype

  for _, k in ipairs(M.key_list()) do
    if vim.list_contains(k.ft, ft) or vim.list_contains(k.ft, '*') then
      vim.keymap.set(k.mode, k.lhs, k.rhs, { buffer = buf, remap = true, desc = 'Java: ' .. k.desc })
    end
  end
end

return M
