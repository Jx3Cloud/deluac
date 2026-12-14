---@mod java-tools.tools.ssr.store saved templates
---
---@brief [[
---Your own templates and the last one you ran, in
---stdpath('state')/java-tools/ssr.json.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---@class java-tools.ssr.Saved
---@field name string
---@field search string
---@field replace? string
---@field constraints? table<string, java-tools.ssr.Constraint>
---@field scope? string

local function file()
  return vim.fs.joinpath(vim.fn.stdpath('state') --[[@as string]], 'java-tools', 'ssr.json')
end

---@return { templates: java-tools.ssr.Saved[], last?: java-tools.ssr.Saved, scope?: string }
function M.read()
  local data = util.json(util.read_file(file())) or {}
  data.templates = data.templates or {}
  return data
end

---@param data table
function M.write(data)
  util.write_file(file(), vim.json.encode(data))
end

---@param tpl java-tools.ssr.Saved
function M.set_last(tpl)
  local data = M.read()
  data.last = tpl
  M.write(data)
end

---Saves a template under its name, replacing one with the same name.
---@param tpl java-tools.ssr.Saved
function M.save(tpl)
  local data = M.read()

  for i, t in ipairs(data.templates) do
    if t.name == tpl.name then
      data.templates[i] = tpl
      M.write(data)
      return
    end
  end

  table.insert(data.templates, tpl)
  M.write(data)
end

---@param name string
function M.delete(name)
  local data = M.read()

  data.templates = vim.tbl_filter(function(t)
    return t.name ~= name
  end, data.templates)

  M.write(data)
end

---The default scope, `project` unless you changed it.
---@return string
function M.scope()
  return M.read().scope or 'project'
end

---@param scope string
function M.set_scope(scope)
  local data = M.read()
  data.scope = scope
  M.write(data)
end

return M
