---@mod java-tools.tools.database.sources.saved saved connections
---
---@brief [[
---Connections added with `:Java database add`, one JSON file per project in
---stdpath('state'). Passwords are only written when the connection asks for it.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---File with saved connections of a project.
---@param root string
---@return string
function M.saved_file(root)
  return vim.fs.joinpath(
    vim.fn.stdpath('state') --[[@as string]],
    'java-tools',
    'db',
    vim.fn.sha256(root):sub(1, 16) .. '.json'
  )
end

---@param root string
---@return java-tools.db.Source[]
function M.saved(root)
  local data = util.json(util.read_file(M.saved_file(root))) or {}

  for _, s in ipairs(data) do
    s.saved = true
    s.origin = 'saved'
  end

  return data
end

---Saves the user's connections. Passwords stay out unless the connection opted in.
---@param root string
---@param list java-tools.db.Source[]
function M.save(root, list)
  local out = {}

  for _, s in ipairs(list) do
    if s.saved then
      local copy = vim.deepcopy(s)
      copy.saved = nil
      copy.origin = nil

      if not copy.save_password then
        copy.password = nil
      end

      table.insert(out, copy)
    end
  end

  util.write_file(M.saved_file(root), vim.json.encode(out), { private = true })
end

return M
