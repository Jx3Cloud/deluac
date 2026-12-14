---@mod java-tools.tools.run.process.command commands that start an app
---
---@brief [[
---Works out what to run for a configuration: the JDK java, the program arguments, the
---command through Maven or Gradle, or the java command with the classpath jdtls resolved.
---@brief ]]

local async = require('java-tools.core.async')
local configs = require('java-tools.tools.run.configs')
local jdtls = require('java-tools.core.jdtls')
local util = require('java-tools.core.util')

local M = {}

---The JDK java of a config.
---@param cfg java-tools.run.Config
---@param root string
---@return string
function M.java_of(cfg, root)
  if cfg.jdk and cfg.jdk ~= '' then
    return vim.fs.joinpath(cfg.jdk, 'bin', 'java')
  end

  local runtimes = require('java-tools.core.runtimes')
  local wanted = require('java-tools.core.version').java(require('java-tools.core.project').get(root).java_version)
  local jdk = wanted and runtimes.jdk(wanted)

  if not jdk and wanted then
    for _, j in ipairs(runtimes.find()) do
      if j.major >= wanted then
        jdk = j
      end
    end
  end

  jdk = jdk or runtimes.jdk()

  return jdk and jdk.java or 'java'
end

---Program arguments of a config, with the active profiles.
---@param cfg java-tools.run.Config
---@return string[]
function M.program_args(cfg)
  local args = configs.words(cfg.args)

  if cfg.profiles and cfg.profiles ~= '' then
    table.insert(args, '--spring.profiles.active=' .. cfg.profiles)
  end

  return args
end

---The command that runs a config through the build tool.
---@param cfg java-tools.run.Config
---@param root string
---@return string[]|nil
function M.build_command(cfg, root)
  local project = require('java-tools.core.project')
  local p = project.get(root)
  local cmd = project.build_cmd(root)

  if not cmd then
    return nil
  end

  if p.build == 'maven' then
    table.insert(cmd, 'spring-boot:run')

    if cfg.profiles and cfg.profiles ~= '' then
      table.insert(cmd, '-Dspring-boot.run.profiles=' .. cfg.profiles)
    end

    if cfg.vm_options and cfg.vm_options ~= '' then
      table.insert(cmd, '-Dspring-boot.run.jvmArguments=' .. cfg.vm_options)
    end

    if cfg.args and cfg.args ~= '' then
      table.insert(cmd, '-Dspring-boot.run.arguments=' .. cfg.args)
    end
  else
    table.insert(cmd, 'bootRun')
    table.insert(cmd, '--console=plain')
    local args = M.program_args(cfg)

    if #args > 0 then
      table.insert(cmd, '--args=' .. table.concat(args, ' '))
    end
  end

  return cmd
end

---Resolves the java command of a config through jdtls. Must run inside async.run.
---@param cfg java-tools.run.Config
---@param root string
---@param client vim.lsp.Client
---@return string[]|nil cmd, string|nil argfile
function M.java_command(cfg, root, client)
  local buf = jdtls.client_buf(client)
  local main, project = cfg.main, cfg.project

  if not project or project == '' then
    local err, mains = async.command(client, 'vscode.java.resolveMainClass', {}, buf)

    if not err then
      for _, m in ipairs(mains or {}) do
        if m.mainClass == main then
          project = m.projectName
        end
      end
    end
  end

  local err, paths = async.command(client, 'vscode.java.resolveClasspath', { main, project or '' }, buf)

  if err or not paths then
    util.error('Could not resolve the classpath of ' .. tostring(main) .. ': ' .. (err and err.message or 'no answer'))
    return nil
  end

  local cp = vim.tbl_filter(function(p)
    return vim.uv.fs_stat(p) ~= nil
  end, paths[2] or {})
  local mp = paths[1] or {}

  local lines = {}

  if #cp > 0 then
    vim.list_extend(lines, { '-cp', '"' .. table.concat(cp, util.sep) .. '"' })
  end

  if #mp > 0 then
    vim.list_extend(lines, { '--module-path', '"' .. table.concat(mp, util.sep) .. '"' })
  end

  local file = vim.fn.tempname() .. '.argfile'
  util.write_file(file, table.concat(lines, '\n'))

  local cmd = { M.java_of(cfg, root) }
  vim.list_extend(cmd, require('java-tools.tools.concurrency.preview').extend(root, configs.words(cfg.vm_options)))
  table.insert(cmd, '@' .. file)
  table.insert(cmd, main)
  vim.list_extend(cmd, M.program_args(cfg))

  return cmd, file
end

return M
