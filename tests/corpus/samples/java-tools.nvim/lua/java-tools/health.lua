---@mod java-tools.health health checks
---
---@brief [[
---`:checkhealth java-tools` checks Neovim, the config, the JDKs, the servers,
---the build tools and every tool's own needs.
---@brief ]]

local health = {}

local h = vim.health

---@param name string
---@param required boolean
---@param hint string
local function executable(name, required, hint)
  if vim.fn.executable(name) == 1 then
    h.ok(name .. ' found')
  elseif required then
    h.error(name .. ' not found', { hint })
  else
    h.warn(name .. ' not found', { hint })
  end
end

function health.check()
  h.start('java-tools')

  if vim.fn.has('nvim-0.12') == 1 then
    h.ok('Neovim ' .. tostring(vim.version()))
  else
    h.error('java-tools needs Neovim 0.12 or newer')
  end

  local config = require('java-tools.config.internal')
  local err = require('java-tools.config.check').validate(config)

  if err then
    h.error(err)
  else
    h.ok('vim.g.java_tools is valid')
  end

  h.start('JDKs')
  local runtimes = require('java-tools.core.runtimes')
  local jdks = runtimes.find()

  if #jdks == 0 then
    h.error('No JDK found', { 'Install one with SDKMAN (sdk install java) or your package manager' })
  end

  for _, jdk in ipairs(jdks) do
    h.ok(('Java %s at %s'):format(jdk.version, jdk.path))
  end

  local java, jerr = runtimes.server_java()

  if java then
    h.ok('Servers run with ' .. java)
  else
    h.error(jerr --[[@as string]])
  end

  h.start('Servers')

  for _, line in ipairs(require('java-tools.core.install').status()) do
    if line:find('not installed', 1, true) then
      h.warn(line, { 'Run :Java install' })
    else
      h.ok(line)
    end
  end

  h.start('Executables')
  executable('curl', true, 'Needed to download servers and search Maven Central')
  executable('tar', true, 'Needed to unpack jdtls')
  executable('unzip', true, 'Needed to unpack VS Code extensions')
  executable('mvn', false, 'Projects without a Maven wrapper need mvn on PATH')
  executable('gradle', false, 'Projects without a Gradle wrapper need gradle on PATH')
  executable('docker', false, 'Needed by the docker tool')

  h.start('Optional plugins')

  if pcall(require, 'dap') then
    h.ok('nvim-dap, for debugging')
  else
    h.warn('nvim-dap not found. Debugging needs it. Running and testing work without it.')
  end

  if pcall(require, 'cmp_nvim_lsp') or pcall(require, 'blink.cmp') then
    h.ok('A completion plugin with LSP capabilities')
  else
    h.info('No nvim-cmp or blink.cmp found. Completion uses the built-in client.')
  end

  for _, lang in ipairs { 'java', 'xml', 'html', 'sql', 'yaml' } do
    if pcall(vim.treesitter.language.add, lang) and vim.treesitter.language.add(lang) then
      h.ok('Tree-sitter parser for ' .. lang)
    else
      h.info('No tree-sitter parser for ' .. lang .. '. Highlighting falls back to syntax files.')
    end
  end

  require('java-tools.core.tools').each('health', function(tool, fn)
    h.start('Tool: ' .. tool.name)
    fn()
  end)

  h.start('Running')
  local any = false

  for _, c in ipairs(vim.lsp.get_clients()) do
    if c.name == 'jdtls' or c.name == 'spring-boot' or c.name == 'java-tools' then
      any = true
      h.ok(c.name .. ' running in ' .. (c.root_dir or '?'))
    end
  end

  if not any then
    h.info('No server is running. They start with the first Java buffer.')
  end
end

return health
