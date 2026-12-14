---@mod java-tools.tools.flyway.schema.config application properties
---
---@brief [[
---Reads a setting from the project's application.properties or application.yml.
---@brief ]]

local util = require('java-tools.core.util')
local watch = require('java-tools.core.watch')

local M = {}

---The application.properties and application.yml files of a project, and the values read from
---them, kept until one could have changed.
---@param root string
---@return { texts: { text: string, yaml: boolean }[], values: table<string, string|false> }
local function config_of(root)
  return watch.memo(root, 'app-property', function()
    local texts, files = {}, {}

    for _, dir in ipairs(require('java-tools.core.project').source_dirs(root, 'resources')) do
      for _, name in ipairs { 'application.properties', 'application.yml', 'application.yaml' } do
        local path = vim.fs.joinpath(dir, name)
        local text = util.file_text(path)

        if text then
          texts[#texts + 1] = { text = text, yaml = name ~= 'application.properties' }
          files[#files + 1] = vim.fs.normalize(path)
        end
      end
    end

    return { texts = texts, values = {} }, files
  end)
end

---@param text string
---@param key string
---@return string|nil
local function in_properties(text, key)
  local v = text:match('\n%s*' .. util.pesc(key) .. '%s*[=:]%s*([^\n]+)')
    or text:match('^%s*' .. util.pesc(key) .. '%s*[=:]%s*([^\n]+)')

  return v and vim.trim(v) or nil
end

---@param text string
---@param key string
---@return string|nil
local function in_yaml(text, key)
  local v = text:match('\n%s*' .. util.pesc(key:match('([^.]+)$')) .. ':%s*([^\n#]+)')

  return v and vim.trim(v) ~= '' and vim.trim(v) or nil
end

---Reads `key=value` from the project's application.properties or `key: value` from yml (flat keys only).
---Tools ask on every request, so the files are read again only when one could have changed.
---@param root string
---@param key string
---@return string|nil
function M.app_property(root, key)
  local config = config_of(root)
  local values = config.values

  if values[key] == nil then
    values[key] = false

    for _, source in ipairs(config.texts) do
      local v = (source.yaml and in_yaml or in_properties)(source.text, key)

      if v then
        values[key] = v
        break
      end
    end
  end

  return values[key] or nil
end

return M
