---@mod java-tools.tools.concurrency.settings spring.threads.virtual.enabled
---
---@brief [[
---Reads whether the project's Spring Boot configuration turns on virtual threads, and
---builds the edit that does. The property exists since Spring Boot 3.2 and needs Java 21
---(JEP 444). It makes Tomcat and Jetty, `@Async` and the scheduler's task executors,
---and the Spring MVC async support run on virtual threads.
---@brief ]]

local util = require('java-tools.core.util')
local watch = require('java-tools.core.watch')

local M = {}

M.KEY = 'spring.threads.virtual.enabled'

---The configuration files of the project, application.properties first.
---@param root string
---@return string[]
local function config_files(root)
  local out = {}

  for _, dir in ipairs(require('java-tools.core.project').source_dirs(root, 'resources')) do
    for _, name in ipairs { 'application.properties', 'application.yml', 'application.yaml' } do
      local path = vim.fs.joinpath(dir, name)

      if util.exists(path) then
        out[#out + 1] = path
      end
    end

    for _, path in ipairs(util.find_files(dir, '^application%-.+%.ya?ml$')) do
      out[#out + 1] = path
    end

    for _, path in ipairs(util.find_files(dir, '^application%-.+%.properties$')) do
      out[#out + 1] = path
    end
  end

  return out
end

---Whether `text` of a properties or YAML file sets the property.
---@param text string
---@return boolean|nil value
local function value_in(text)
  local v = text:match('spring%.threads%.virtual%.enabled%s*[=:]%s*(%a+)')
    or text:match('\n%s+threads:%s*\n%s+virtual:%s*\n%s+enabled:%s*(%a+)')
    or text:match('^%s*threads:%s*\n%s+virtual:%s*\n%s+enabled:%s*(%a+)')

  if v then
    return v == 'true'
  end
end

---Whether any configuration file mentions the property, and the first file that could take it.
---Every Java file that is checked asks, so the answer is kept until a configuration file could
---have changed.
---@param root string
---@return { set: boolean, enabled: boolean, target?: string }
function M.read(root)
  return watch.memo(root, 'concurrency.settings', function()
    local files = config_files(root)
    local out = { set = false, enabled = false, target = files[1] }

    for _, path in ipairs(files) do
      local v = value_in(util.file_text(path) or '')

      if v ~= nil then
        out.set = true
        out.enabled = out.enabled or v
      end
    end

    return out, files
  end)
end

---The edit that turns the property on in the first configuration file.
---@param path string
---@return { title: string, edits: table[] }|nil
function M.fix(path)
  local text = util.file_text(path) or ''
  local base = vim.fs.basename(path)
  local edit

  if base:match('%.properties$') then
    local lead = (text == '' or text:sub(-1) == '\n') and '' or '\n'
    edit = { s = #text + 1, e = #text + 1, text = lead .. M.KEY .. '=true\n' }
  else
    local s, spring_end = text:find('\nspring:[ \t]*\n')
    local top = text:find('^spring:[ \t]*\n')

    if text:find('\n%s+threads:') or text:find('^%s*threads:') then
      return nil
    elseif s or top then
      local at = top and select(2, text:find('^spring:[ \t]*\n')) or spring_end
      local child = text:sub(at + 1):match('^([ \t]+)%S') or '  '
      edit = {
        s = at + 1,
        e = at + 1,
        text = ('%sthreads:\n%s%svirtual:\n%s%s%senabled: true\n'):format(child, child, child, child, child, child),
      }
    else
      local lead = (text == '' or text:sub(-1) == '\n') and '' or '\n'
      edit = { s = #text + 1, e = #text + 1, text = lead .. 'spring:\n  threads:\n    virtual:\n      enabled: true\n' }
    end
  end

  edit.path = path

  return { title = ('Enable virtual threads in %s'):format(base), edits = { edit } }
end

return M
