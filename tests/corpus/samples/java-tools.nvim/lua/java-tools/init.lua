---@toc java-tools.contents

---@mod java-tools.intro Introduction
---@brief [[
---java-tools makes Neovim a Java IDE for Spring Boot, JPA, Maven and Gradle work.
---
---It installs and runs Eclipse jdtls (the compiler and analysis engine VS Code uses),
---the Java debug adapter and test runner, and the Spring Boot language server. Its
---own tools add the rest: code generation, tests, run configurations, Maven and
---Gradle, the Spring Initializr, JPA entities, Flyway migrations, Thymeleaf and more.
---
---It's a filetype plugin and needs no `setup` call. See |java-tools.config|.
---
---Every feature is a tool in its own folder, see |java-tools.tools|.
---@brief ]]

---@mod java-tools

local M = {}

local attached = {} ---@type table<integer, boolean>
local started = false

---Whether a non-Java buffer belongs to a Java build.
---@param buf integer
---@return boolean
local function in_java_project(buf)
  local path = vim.api.nvim_buf_get_name(buf)

  if path == '' or path:match('^%a+://') then
    return false
  end

  return vim.fs.root(path, { 'pom.xml', 'build.gradle', 'build.gradle.kts', 'settings.gradle', 'mvnw', 'gradlew' })
    ~= nil
end

local function start()
  if started then
    return
  end

  started = true

  local config = require('java-tools.config.internal')
  local install = require('java-tools.core.install')
  local missing = install.missing()

  require('java-tools.core.tools').setup()
  require('java-tools.core.commands').define_plugs()
  require('java-tools.core.server').enable()

  if #missing > 0 and config.install.auto then
    require('java-tools.core.util').notify(
      'java-tools is installing ' .. table.concat(missing, ', ') .. '. jdtls starts when it is done.'
    )
    install.ensure(missing, function()
      require('java-tools.core.jdtls').enable()
    end)
  else
    require('java-tools.core.jdtls').enable()
  end
end

---Sets java-tools up for a buffer. The plugin calls it on FileType.
---@param buf integer
function M.attach(buf)
  local ft = vim.bo[buf].filetype

  if ft ~= 'java' and not in_java_project(buf) then
    return
  end

  start()

  if attached[buf] then
    return
  end

  attached[buf] = true

  vim.api.nvim_create_autocmd('BufWipeout', {
    buffer = buf,
    once = true,
    callback = function()
      attached[buf] = nil
    end,
  })

  require('java-tools.core.commands').set_keys(buf)

  -- Warm the project index in the background, so the first JPQL, Spring or Thymeleaf
  -- completion already has entities and controllers. It reads files in small slices.
  if ft == 'java' then
    vim.defer_fn(function()
      if not vim.api.nvim_buf_is_valid(buf) then
        return
      end

      local p = require('java-tools.core.project').of(buf)

      if p.uses.jpa or p.uses.thymeleaf or p.uses.spring_boot then
        require('java-tools.java.index').get(p.root)
      end
    end, 300)
  end
end

---Loads a `jdt://` URI or a `.class` file into `buf` as decompiled source.
---@param buf integer
---@param name string
function M.open_classfile(buf, name)
  start()
  local tool = require('java-tools.core.tools').get('decompile')

  if tool then
    tool.open(buf, name)
  end
end

---Text for a status line: the state of jdtls for the current buffer's project.
---
---It's empty outside Java projects.
---@return string
function M.statusline()
  if not started then
    return ''
  end

  local jdtls = require('java-tools.core.jdtls')
  local path = vim.api.nvim_buf_get_name(0)

  if path == '' then
    return ''
  end

  local status = jdtls.status[require('java-tools.core.project').root(path)]

  if not status then
    return ''
  end

  local icons = { starting = '󰔟 Java', indexing = '󰔟 Java indexing', ready = ' Java', error = ' Java' }

  return icons[status] or ''
end

---Runs an action, like `require('java-tools').run('test', 'nearest')`.
---@param tool string
---@param action string
---@param args? string[]
function M.run(tool, action, args)
  start()
  local a = require('java-tools.core.commands').find(tool, action)

  if not a then
    error(('java-tools: no action %s %s'):format(tool, action))
  end

  a.impl(args or {}, { range = 0 })
end

return M
