---@mod java-tools.tools.flyway Flyway migrations and SQL
---
---@brief [[
---Knows the schema the migrations build (see |java-tools.tools.flyway.schema|) and
---uses it everywhere:
---
---  - Table and column completion, hover and go-to in .sql files and native queries
---  - Go to where a table or column was created, and to the entity that maps it
---  - New migrations with the next version number
---  - A migration generated from the entities: new tables, columns, keys and type
---    changes, opened unsaved so you review it and `:w`
---  - A panel of migrations and what each one changes
---  - flyway migrate, info, validate, repair and clean through Maven or Gradle
---
---Projects without Flyway still get all of it for the schema.sql Spring runs.
---
---Actions (`:Java flyway {action}`):
---  new       New empty migration                          <leader>jwn
---  generate  Migration from entity changes                <leader>jwg
---  panel     Migrations panel                             <leader>jwp
---  migrate   flyway:migrate                               <leader>jwm
---  info      flyway:info                                  <leader>jwi
---  validate  flyway:validate
---  repair    flyway:repair
---  clean     flyway:clean (asks first)
---@brief ]]

local M = {
  desc = 'Flyway migrations: schema model, SQL completion, generated migrations',
}

local function root()
  return require('java-tools.core.project').root_of(0)
end

local function actions()
  return require('java-tools.tools.flyway.actions')
end

local function provider()
  return require('java-tools.tools.flyway.provider')
end

local function goal(name)
  return {
    desc = 'Run flyway ' .. name .. ' through the build tool',
    impl = function()
      actions().run(root(), name)
    end,
    ft = { 'java', 'sql' },
  }
end

M.actions = {
  new = {
    desc = 'Create a migration with the next version',
    impl = function(args)
      actions().new(root(), #args > 0 and table.concat(args, ' ') or nil)
    end,
    ft = { 'java', 'sql' },
  },
  generate = {
    desc = 'Generate a migration from entity changes',
    impl = function()
      actions().generate(root())
    end,
    ft = { 'java', 'sql' },
  },
  panel = {
    desc = 'Migrations and what they change',
    impl = function()
      actions().panel(root())
    end,
    ft = { 'java', 'sql' },
  },
  migrate = goal('migrate'),
  info = goal('info'),
  validate = goal('validate'),
  repair = goal('repair'),
  clean = goal('clean'),
}

M.keys = {
  { 'wn', 'new', ft = { 'java', 'sql' } },
  { 'wg', 'generate', ft = { 'java', 'sql' } },
  { 'wp', 'panel', ft = { 'java', 'sql' } },
  { 'wm', 'migrate', ft = { 'java', 'sql' } },
  { 'wi', 'info', ft = { 'java', 'sql' } },
}

M.server = {
  filetypes = { 'sql' },
  trigger_characters = { '.', ' ' },
  completion = function(ctx)
    return provider().completion(ctx)
  end,
  hover = function(ctx)
    return provider().hover(ctx)
  end,
  definition = function(ctx)
    return provider().definition(ctx)
  end,
  commands = {
    ['java-tools.flyway.generate'] = function(args)
      vim.schedule(function()
        actions().generate(args[1] or root())
      end)
    end,
  },
}

return M
