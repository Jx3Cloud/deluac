---@mod java-tools.commands.core the actions that belong to no tool
---
---@brief [[
---The top level actions of `:Java`: install, trust, restart, clean, stop, log, progress,
---info and keys. They manage jdtls and the plugin itself, and belong to no tool.
---@brief ]]

local tools = require('java-tools.core.tools')
local util = require('java-tools.core.util')
local keys = require('java-tools.core.commands.keys')
---@type table<string, java-tools.Action>
---@type table<string, java-tools.Action>
return {
  install = {
    desc = 'Install missing servers, or the named ones',
    impl = function(args)
      local install = require('java-tools.core.install')

      if args[1] == 'update' then
        install.update(vim.list_slice(args, 2))
        return
      end

      local missing = #args > 0 and args or install.missing()

      if #missing == 0 then
        util.notify('Everything is installed:\n' .. table.concat(install.status(), '\n'))
        return
      end

      install.ensure(missing, function(errors)
        if vim.tbl_isempty(errors) then
          util.notify('Installed ' .. table.concat(missing, ', ') .. '. Starting jdtls.')
          require('java-tools.core.jdtls').restart()
        end
      end)
    end,
    complete = function()
      local names = { 'update' }

      for _, c in ipairs(require('java-tools.core.install').components) do
        table.insert(names, c.name)
      end

      return names
    end,
  },
  trust = {
    desc = 'Trust this project so its build imports, or stop trusting it',
    impl = function(args)
      local trust = require('java-tools.core.trust')
      local jdtls = require('java-tools.core.jdtls')
      local root =
        jdtls.root(vim.api.nvim_buf_get_name(0) ~= '' and vim.api.nvim_buf_get_name(0) or (vim.fn.getcwd() .. '/x'))

      local function apply(trusted)
        trust.set(root, trusted)
        util.notify(
          ('%s is %s. Restarting jdtls.'):format(vim.fs.basename(root), trusted and 'trusted' or 'not trusted')
        )
        jdtls.restart()
      end

      if args[1] == 'yes' or args[1] == 'no' then
        return apply(args[1] == 'yes')
      end

      local choices = { 'Trust it and import the build', 'Stop trusting it' }

      vim.ui.select(choices, {
        prompt = ('%s is %s'):format(vim.fs.basename(root), trust.trusted(root) and 'trusted' or 'not trusted'),
      }, function(choice)
        if choice then
          apply(choice == choices[1])
        end
      end)
    end,
    complete = function()
      return { 'yes', 'no' }
    end,
  },
  restart = {
    desc = 'Restart jdtls',
    impl = function()
      require('java-tools.core.jdtls').restart()
    end,
  },
  clean = {
    desc = 'Wipe the jdtls workspace of this project and restart, which fixes most broken imports',
    impl = function()
      require('java-tools.core.jdtls').restart(true)
    end,
  },
  stop = {
    desc = 'Stop jdtls',
    impl = function()
      require('java-tools.core.jdtls').stop()
    end,
  },
  log = {
    desc = 'Open the jdtls log of this project',
    impl = function()
      local jdtls = require('java-tools.core.jdtls')
      local root = jdtls.root(vim.api.nvim_buf_get_name(0))
      local log = vim.fs.joinpath(jdtls.workspace(root), '.metadata', '.log')

      if util.exists(log) then
        vim.cmd('botright split ' .. vim.fn.fnameescape(log))
        vim.cmd('normal! G')
      else
        util.warn('No log yet at ' .. log)
      end
    end,
  },
  progress = {
    desc = 'Full text of recent jdtls progress, with the URLs and paths',
    impl = function()
      local log = require('java-tools.core.jdtls').progress_log
      util.scratch('java-tools://progress', #log > 0 and log or { 'No progress yet' })
      vim.cmd('normal! G')
    end,
  },
  info = {
    desc = 'Servers, versions, JDKs and tools in use',
    impl = function()
      local lines = { '# java-tools', '', '## Servers' }
      vim.list_extend(lines, require('java-tools.core.install').status())
      table.insert(lines, '')
      table.insert(lines, '## JDKs')

      for _, jdk in ipairs(require('java-tools.core.runtimes').find()) do
        table.insert(lines, ('%-4d %-12s %s'):format(jdk.major, jdk.version, jdk.path))
      end

      table.insert(lines, '')
      table.insert(lines, '## Running')

      for _, c in ipairs(vim.lsp.get_clients()) do
        if c.name == 'jdtls' or c.name == 'spring-boot' or c.name == 'java-tools' then
          table.insert(lines, ('%-12s %s'):format(c.name, c.root_dir or ''))
        end
      end

      table.insert(lines, '')
      table.insert(lines, '## Tools')

      for _, name in ipairs(tools.names()) do
        local tool = tools.get(name)
        table.insert(lines, ('%-12s %s %s'):format(name, tool and 'on ' or 'off', tool and tool.desc or ''))
      end

      util.scratch('java-tools://info', lines, { filetype = 'markdown' })
    end,
  },
  keys = {
    desc = 'List the keys java-tools set',
    impl = function()
      local lines = {}

      for _, k in ipairs(keys.key_list()) do
        table.insert(lines, ('%-14s %-28s %s'):format(k.lhs, k.id, k.desc))
      end

      util.scratch('java-tools://keys', lines)
    end,
  },
}
