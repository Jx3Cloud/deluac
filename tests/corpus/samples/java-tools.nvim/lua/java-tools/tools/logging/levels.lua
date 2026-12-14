---@mod java-tools.tools.logging.levels logging.level properties
---
---@brief [[
---Sets `logging.level.<name>` in application.properties or application.yml, and on
---the running app through Actuator when one is up.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---Sets a key in .properties text, replacing it or appending it.
---@param text string
---@param key string
---@param value string
---@return string
function M.set_property(text, key, value)
  local lines = util.lines(text)
  local pat = '^%s*' .. util.pesc(key) .. '%s*[=:]'

  for i, line in ipairs(lines) do
    if line:match(pat) then
      lines[i] = key .. '=' .. value
      return table.concat(lines, '\n')
    end
  end

  if lines[#lines] == '' then
    lines[#lines] = key .. '=' .. value
    table.insert(lines, '')
  else
    table.insert(lines, key .. '=' .. value)
  end

  return table.concat(lines, '\n')
end

---Sets `logging.level.<name>` in YAML text. Logger names stay one key, as Spring
---reads `logging.level.com.acme: DEBUG` from `logging: level: com.acme: DEBUG`.
---@param text string
---@param name string
---@param value string
---@return string
function M.set_yaml(text, name, value)
  local lines = util.lines(text)
  local logging, level

  for i, line in ipairs(lines) do
    if line:match('^logging:%s*$') then
      logging = i
    elseif logging and not level and line:match('^%s+level:%s*$') then
      level = i
    elseif logging and line:match('^%S') and i > logging then
      if not level then
        break
      end
    end

    if level and i > level then
      local indent = line:match('^(%s*)')

      if #indent <= #lines[level]:match('^(%s*)') and line:match('%S') then
        break
      end

      local k = line:match('^%s*([^:]+):')

      if k and vim.trim(k):gsub('^["\']', ''):gsub('["\']$', '') == name then
        lines[i] = line:gsub(':%s*.*$', ': ' .. value)
        return table.concat(lines, '\n')
      end
    end
  end

  if level then
    local indent = lines[level]:match('^(%s*)') .. '  '
    table.insert(lines, level + 1, ('%s%s: %s'):format(indent, name, value))
  elseif logging then
    table.insert(lines, logging + 1, '  level:')
    table.insert(lines, logging + 2, ('    %s: %s'):format(name, value))
  else
    if lines[#lines] ~= '' then
      table.insert(lines, '')
    end

    vim.list_extend(lines, { 'logging:', '  level:', ('    %s: %s'):format(name, value), '' })
  end

  return table.concat(lines, '\n')
end

---The application config file of a project: properties first, then yml.
---@param root string
---@return string|nil
function M.config_file(root)
  for _, dir in ipairs(require('java-tools.core.project').source_dirs(root, 'resources')) do
    for _, name in ipairs { 'application.properties', 'application.yml', 'application.yaml' } do
      local p = vim.fs.joinpath(dir, name)

      if util.exists(p) then
        return p
      end
    end
  end

  local dirs = require('java-tools.core.project').source_dirs(root, 'resources')

  return dirs[1] and vim.fs.joinpath(dirs[1], 'application.properties') or nil
end

---Sets a top-level dotted key in YAML text, which Spring Boot reads like the nested form.
---@param text string
---@param key string
---@param value string
---@return string
function M.set_flat_yaml(text, key, value)
  local lines = util.lines(text)
  local pat = '^' .. util.pesc(key) .. ':'

  for i, line in ipairs(lines) do
    if line:match(pat) then
      lines[i] = ('%s: %s'):format(key, value)
      return table.concat(lines, '\n')
    end
  end

  if lines[#lines] == '' then
    table.remove(lines)
  end

  table.insert(lines, ('%s: %s'):format(key, value))
  table.insert(lines, '')

  return table.concat(lines, '\n')
end

---Saves the text of a file, through its buffer when it is loaded.
---@param path string
---@param new string
function M.save(path, new)
  local buf = vim.fn.bufnr(path)

  if buf ~= -1 and vim.api.nvim_buf_is_loaded(buf) then
    vim.api.nvim_buf_set_lines(buf, 0, -1, false, util.lines(new))
    vim.api.nvim_buf_call(buf, function()
      vim.cmd('silent! write')
    end)
  else
    util.write_file(path, new)
  end
end

---Writes `key=value` into the application config file.
---@param root string
---@param key string
---@param value string
---@return string|nil path
function M.write_key(root, key, value)
  local path = M.config_file(root)

  if not path then
    util.warn('No src/main/resources folder to put ' .. key .. ' in')
    return nil
  end

  local text = util.file_text(path) or ''

  local yaml = not path:match('%.properties$')

  M.save(path, yaml and M.set_flat_yaml(text, key, value) or M.set_property(text, key, value))

  return path
end

---Writes the level into the config file, through its buffer when it is loaded.
---@param root string
---@param name string
---@param level string
---@return string|nil path
function M.write(root, name, level)
  local path = M.config_file(root)

  if not path then
    util.warn('No src/main/resources folder to put the level in')
    return nil
  end

  local text = util.file_text(path) or ''

  local properties = path:match('%.properties$')

  M.save(path, properties and M.set_property(text, 'logging.level.' .. name, level) or M.set_yaml(text, name, level))

  return path
end

return M
