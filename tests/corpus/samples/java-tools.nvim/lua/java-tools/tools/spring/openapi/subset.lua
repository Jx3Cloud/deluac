---@mod java-tools.tools.spring.openapi.subset OpenAPI endpoint subset
---
---@brief [[
---Cuts a spec down to the endpoint under the cursor, or to every endpoint of the
---current controller file.
---@brief ]]

local yaml = require('java-tools.tools.spring.openapi.yaml')

local M = {}

---A mapping path the way springdoc prints it: one leading slash, no regex in variables.
---@param path string
---@return string
local function normalize_path(path)
  path = path:gsub('{([%w_]+):[^}]*}', '{%1}'):gsub('//+', '/')

  if path:sub(1, 1) ~= '/' then
    path = '/' .. path
  end

  return #path > 1 and path:gsub('/$', '') or path
end

---The paths and methods of the endpoint under the cursor, or of every endpoint in the file.
---@param r string
---@return table<string, table<string, boolean>> path -> lower-case methods
function M.endpoints_here(r)
  local file = vim.api.nvim_buf_get_name(0)
  local row = vim.api.nvim_win_get_cursor(0)[1] - 1
  local model = require('java-tools.java.index').model(r)
  local in_file, method = {}, nil

  for _, m in ipairs(model.mappings) do
    if m.path_file == file then
      in_file[#in_file + 1] = m

      if m.method.row <= row and (not method or m.method.row > method.row) then
        method = m.method
      end
    end
  end

  local wanted = {}

  for _, m in ipairs(in_file) do
    if not method or m.method == method then
      local path = normalize_path(m.path)
      wanted[path] = wanted[path] or {}
      wanted[path][m.verb:lower()] = true
    end
  end

  return wanted
end

---Only the parts of `doc` for the given endpoints. Components stay, so refs resolve.
---@param doc table
---@param wanted table<string, table<string, boolean>>
---@return table|nil
function M.subset(doc, wanted)
  local paths = yaml.map()
  local count = 0

  for path, item in pairs(doc.paths or {}) do
    local methods = wanted[path]

    if methods then
      local picked = yaml.map()

      for verb, op in pairs(item) do
        if methods[verb] or methods.any then
          picked[verb] = op
          count = count + 1
        end
      end

      paths[path] = picked
    end
  end

  if count == 0 then
    return nil
  end

  local out = yaml.map()
  out.openapi = doc.openapi
  out.info = doc.info
  out.paths = paths
  out.components = doc.components

  return out
end

return M
