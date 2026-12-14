---@mod java-tools.tools.spring.initializr.form.filter Initializr dependency filter
---
---@brief [[
---Decides which dependencies match the filter text, and how well, so the cursor can
---land on the best match.
---@brief ]]

local M = {}

---@param dep table
---@param filter string
---@return boolean
function M.matches(dep, filter)
  if filter == '' then
    return true
  end

  local hay = ((dep.name or '') .. ' ' .. (dep.id or '') .. ' ' .. (dep.description or '')):lower()

  for word in filter:lower():gmatch('%S+') do
    if not hay:find(word, 1, true) then
      return false
    end
  end

  return true
end

---How well a dependency matches the filter, so the cursor lands on the best one.
---`h2` should find H2 Database before OAuth2 Client.
---@param dep table
---@param filter string
---@return integer
function M.score(dep, filter)
  local f = vim.trim(filter:lower())
  local name, id = (dep.name or ''):lower(), (dep.id or ''):lower()

  if f == '' then
    return 0
  elseif id == f or name == f then
    return 4
  elseif vim.startswith(name, f) or vim.startswith(id, f) then
    return 3
  elseif (' ' .. name):find(' ' .. f, 1, true) or ('-' .. id):find('-' .. f, 1, true) then
    return 2
  elseif name:find(f, 1, true) then
    return 1
  end

  return 0
end

return M
