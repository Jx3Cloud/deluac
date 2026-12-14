---@mod java-tools.jdtls.cmd the command line that starts jdtls
---
---@brief [[
---Builds the java command for one project: the launcher jar, the platform
---configuration, the memory limits, the Lombok agent and the class data archive.
---@brief ]]

local config = require('java-tools.config.internal')
local roots = require('java-tools.core.jdtls.root')
local util = require('java-tools.core.util')

local M = {}

---Arguments that start jdtls, or nil and why it can't start.
---@param root string
---@return string[]|nil cmd, string|nil err
function M.cmd(root)
  local install = require('java-tools.core.install')
  local java, err = require('java-tools.core.runtimes').server_java()

  if not java then
    return nil, err
  end

  local home = install.path('jdtls')

  if not home then
    return nil, 'jdtls is not installed. Run :Java install'
  end

  local launcher = vim.fn.glob(vim.fs.joinpath(home, 'plugins', 'org.eclipse.equinox.launcher_*.jar'), true, true)[1]
  local os_name = util.is_win and 'win' or (vim.fn.has('mac') == 1 and 'mac' or 'linux')

  if vim.fn.has('mac') == 1 and vim.uv.os_uname().machine == 'arm64' then
    os_name = 'mac_arm'
  elseif os_name == 'linux' and vim.uv.os_uname().machine == 'aarch64' then
    os_name = 'linux_arm'
  end

  local shared = vim.fs.joinpath(home, 'config_' .. os_name)
  local own =
    vim.fs.joinpath(vim.fn.stdpath('cache') --[[@as string]], 'java-tools', 'jdtls-config', install.wanted('jdtls'))
  vim.fn.mkdir(own, 'p')

  local cmd = {
    java,
    '-Declipse.application=org.eclipse.jdt.ls.core.id1',
    '-Dosgi.bundles.defaultStartLevel=4',
    '-Declipse.product=org.eclipse.jdt.ls.core.product',
    '-Dosgi.checkConfiguration=true',
    '-Dosgi.sharedConfiguration.area=' .. shared,
    '-Dosgi.sharedConfiguration.area.readOnly=true',
    '-Dosgi.configuration.cascaded=true',
    '-Dlog.level=ALL',
    -- Start small and grow. Big builds can raise the cap through jdtls.jvm_args.
    '-Xms100m',
    '-Xmx2G',
    '-XX:+UseParallelGC',
    '-XX:GCTimeRatio=4',
    '-XX:AdaptiveSizePolicyWeight=90',
    '-Dsun.zip.disableMemoryMapping=true',
    '--add-modules=ALL-SYSTEM',
    '--add-opens',
    'java.base/java.util=ALL-UNNAMED',
    '--add-opens',
    'java.base/java.lang=ALL-UNNAMED',
  }

  local lombok = config.jdtls.lombok and install.path('lombok')

  -- The JVM keeps loaded classes in this archive and maps it on the next start. With
  -- the Lombok agent it needs a diagnostic flag that newer JDKs dropped, so there the
  -- archive is left out rather than stopping jdtls from starting.
  local archive_with_agent = { '-XX:+UnlockDiagnosticVMOptions', '-XX:+AllowArchivingWithJavaAgent' }

  if not lombok or require('java-tools.core.runtimes').accepts(java, archive_with_agent) then
    vim.list_extend(cmd, {
      '-XX:+AutoCreateSharedArchive',
      '-XX:SharedArchiveFile=' .. vim.fs.joinpath(own, 'jdtls.jsa'),
    })

    if lombok then
      vim.list_extend(cmd, archive_with_agent)
    end
  end

  if lombok then
    table.insert(cmd, '-javaagent:' .. vim.fs.joinpath(lombok, 'lombok.jar'))
  end

  vim.list_extend(cmd, config.jdtls.jvm_args)
  vim.list_extend(cmd, { '-jar', launcher, '-configuration', own, '-data', roots.workspace(root) })

  return cmd
end

return M
