---@mod java-tools.tools.database.console.store Console storage
---
---@brief [[
---Where console files and the query history of a project live under `stdpath('state')`,
---and the file that maps console folders back to their projects.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---@param root string
---@return string
local function dir(root, kind)
  local d =
    vim.fs.joinpath(vim.fn.stdpath('state') --[[@as string]], 'java-tools', 'db', kind, vim.fn.sha256(root):sub(1, 16))
  vim.fn.mkdir(d, 'p', tonumber('700', 8))
  return d
end

---File mapping console folders back to project roots.
---@return string
function M.index_file()
  return vim.fs.joinpath(vim.fn.stdpath('state') --[[@as string]], 'java-tools', 'db', 'consoles', 'roots.json')
end

---Remembers which project a console folder belongs to.
---@param root string
function M.remember_root(root)
  local data = util.json(util.read_file(M.index_file())) or {}
  local key = vim.fn.sha256(root):sub(1, 16)

  if data[key] ~= root then
    data[key] = root
    util.write_file(M.index_file(), vim.json.encode(data), { private = true })
  end
end

---@param root string
---@param src java-tools.db.Source
---@return string
function M.file(root, src)
  local name = src.name:gsub('[^%w._-]+', '_'):gsub('^_+', ''):gsub('_+$', ''):sub(1, 60)
  return vim.fs.joinpath(dir(root, 'consoles'), name .. '-' .. src.id .. '.sql')
end

---History file of a project.
---@param root string
---@return string
function M.history_file(root)
  return vim.fs.joinpath(dir(root, 'history'), 'history.jsonl')
end

return M
