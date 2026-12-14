---@mod java-tools.tools.run.configs run configurations
---
---@brief [[
---Run configurations of a project, kept in stdpath('state')/java-tools/run/ so the
---project folder stays clean. Configurations import from
---.idea/workspace.xml and .idea/runConfigurations/*.xml.
---@brief ]]

local idea = require('java-tools.tools.run.configs.idea')
local text = require('java-tools.tools.run.configs.text')
local util = require('java-tools.core.util')

local M = {
  parse_idea = idea.parse_idea,
  idea = idea.idea,
  to_lines = text.to_lines,
  from_lines = text.from_lines,
  words = text.words,
}

---@class java-tools.run.Config
---@field name string
---@field type 'application'|'spring-boot'|'junit'|'source' `source` is a Java file outside a build, `main` is its path.
---@field main string|nil Fully qualified main class.
---@field project string|nil jdtls project (module) name.
---@field vm_options string|nil
---@field args string|nil Program arguments.
---@field env table<string, string>|nil
---@field profiles string|nil Active Spring profiles, comma separated.
---@field cwd string|nil
---@field jdk string|nil JDK home.
---@field build_before boolean|nil Build before launch. Default true.
---@field runner 'java'|'build'|nil Start with java directly, or through mvn spring-boot:run / gradle bootRun.
---@field test_class string|nil For junit configs.
---@field test_method string|nil
---@field test_package string|nil
---@field source string|nil `idea` when imported from .idea.

---@param root string
---@return string
function M.file(root)
  local name = vim.fs.basename(root):gsub('[^%w._-]', '_')

  return vim.fs.joinpath(
    vim.fn.stdpath('state') --[[@as string]],
    'java-tools',
    'run',
    name .. '-' .. vim.fn.sha256(root):sub(1, 8) .. '.json'
  )
end

---@param root string
---@return { configs: java-tools.run.Config[], last?: string, groups?: java-tools.run.Group[] }
function M.load(root)
  local data = util.json(util.read_file(M.file(root)))

  if type(data) ~= 'table' or type(data.configs) ~= 'table' then
    data = { configs = {} }
  end

  return data
end

---@param root string
---@param data { configs: java-tools.run.Config[], last?: string }
function M.save(root, data)
  util.write_file(M.file(root), vim.json.encode(data), { private = true })
end

---@param root string
---@param name string
---@return java-tools.run.Config|nil
function M.get(root, name)
  for _, c in ipairs(M.load(root).configs) do
    if c.name == name then
      return c
    end
  end
end

---Adds or replaces a config by name.
---@param root string
---@param cfg java-tools.run.Config
---@param old_name? string The name it had, when renamed.
function M.put(root, cfg, old_name)
  local data = M.load(root)
  local replaced = false

  for i, c in ipairs(data.configs) do
    if c.name == (old_name or cfg.name) then
      data.configs[i] = cfg
      replaced = true
    end
  end

  if not replaced then
    table.insert(data.configs, cfg)
  end

  M.save(root, data)
end

---@param root string
---@param name string
function M.remove(root, name)
  local data = M.load(root)
  data.configs = vim.tbl_filter(function(c)
    return c.name ~= name
  end, data.configs)
  M.save(root, data)
end

---@param root string
---@param name string
function M.set_last(root, name)
  local data = M.load(root)
  data.last = name
  M.save(root, data)
end
---Imports .idea configurations, keeping ones already there.
---@param root string
---@return integer count
function M.import(root)
  local data = M.load(root)
  local have = {}

  for _, c in ipairs(data.configs) do
    have[c.name] = true
  end

  local n = 0

  for _, c in ipairs(idea.idea(root)) do
    if not have[c.name] then
      table.insert(data.configs, c)
      n = n + 1
    end
  end

  if n > 0 then
    M.save(root, data)
  end

  return n
end

return M
