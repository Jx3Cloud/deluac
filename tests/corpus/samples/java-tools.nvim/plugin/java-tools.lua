if vim.g.loaded_java_tools then
  return
end
vim.g.loaded_java_tools = true

if vim.fn.has('nvim-0.12') ~= 1 then
  vim.notify_once('java-tools needs Neovim 0.12 or newer', vim.log.levels.ERROR)
  return
end

-- Spring config files get filetypes the servers know.
vim.filetype.add {
  pattern = {
    ['.*/src/main/resources/application.*%.properties'] = 'jproperties',
    ['.*/src/test/resources/application.*%.properties'] = 'jproperties',
    ['.*/src/main/resources/bootstrap.*%.properties'] = 'jproperties',
    ['.*/META%-INF/additional%-spring%-configuration%-metadata%.json'] = 'json',
    -- Gradle version catalogs, the default libs one and named ones alike.
    ['.*%.versions%.toml'] = 'toml',
  },
}

local group = vim.api.nvim_create_augroup('java-tools', { clear = true })

-- Everything loads on the first Java buffer, or on a project file of a Java build.
local PROJECT_FILETYPES = {
  java = true,
  xml = true,
  groovy = true,
  kotlin = true,
  jproperties = true,
  yaml = true,
  sql = true,
  html = true,
  toml = true,
  dockerfile = true,
  ['yaml.docker-compose'] = true,
}

vim.api.nvim_create_autocmd('FileType', {
  group = group,
  pattern = vim.tbl_keys(PROJECT_FILETYPES),
  callback = function(args)
    require('java-tools').attach(args.buf)
  end,
})

-- Decompiled classes and jar contents, opened from definitions into libraries.
vim.api.nvim_create_autocmd('BufReadCmd', {
  group = group,
  pattern = { 'jdt://*', '*.class' },
  callback = function(args)
    require('java-tools').open_classfile(args.buf, args.match)
  end,
})

-- Starting a project happens before any Java buffer exists, so these two keys are
-- global. They only run a command, so nothing loads until they're pressed.
local keymaps = vim.g.java_tools and type(vim.g.java_tools) == 'table' and vim.g.java_tools.keymaps

if keymaps ~= false then
  local prefix = type(keymaps) == 'table' and keymaps.prefix or '<leader>j'

  vim.keymap.set('n', prefix .. 'nn', '<cmd>Java initializr new<cr>', { desc = 'Java: New Spring Boot project' })
  vim.keymap.set('n', prefix .. 'nN', '<cmd>Java new project<cr>', { desc = 'Java: New project' })
end

vim.api.nvim_create_user_command('Java', function(opts)
  require('java-tools.core.commands').run(opts)
end, {
  nargs = '*',
  range = true,
  bang = true,
  desc = 'Java tools',
  complete = function(arg_lead, cmdline)
    return require('java-tools.core.commands').complete(arg_lead, cmdline)
  end,
})
