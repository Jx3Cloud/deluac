---@mod java-tools.tools.jpa JPA, Hibernate and Spring Data
---
---@brief [[
---JPA Buddy in Neovim, for projects that use JPA:
---
---  - JPQL/HQL completion, checks, hover and go-to inside @Query, @NamedQuery and
---    createQuery strings, SQL completion inside native queries
---  - Spring Data query method names: completion and checks of every property
---  - Entity inspections, Hibernate pitfalls and checks against the migrations
---  - Hover docs for Spring, JPA, Hibernate, Lombok, validation and JUnit annotations
---  - Generators: repository, DTO/record/projection, entity from a table, DDL
---  - An entities panel and jumps between entity, repository, table and migration
---
---Actions (`:Java jpa {action}`):
---  entities    Panel of entities, attributes and relations     <leader>jpe
---  repository  Create a repository for an entity              <leader>jpr
---  dto         Create a DTO, record or projection              <leader>jpd
---  ddl         Show the DDL of an entity                       <leader>jpD
---  entity      Create an entity from a table                   <leader>jpt
---  goto        Jump between entity, repository and table       <leader>jpg
---  run         Run the JPQL or derived method under the cursor <leader>jpq
---              in the grid, with the SQL Hibernate generates
---  sql-log     Restart an app with SQL logging and flag N+1    <leader>jpl
---@brief ]]

local M = {
  desc = 'JPA, Hibernate and Spring Data: queries, inspections, generators',
}

local function provider()
  return require('java-tools.tools.jpa.provider')
end

local function root()
  return require('java-tools.core.project').root_of(0)
end

---Entity class in the current buffer, if any.
local function current_entity()
  local path = vim.api.nvim_buf_get_name(0)
  local idx = require('java-tools.java.index')
  local m = idx.model(root())

  for _, e in pairs(m.entities) do
    if e.path == path then
      return e.class
    end
  end

  for _, r in ipairs(m.repositories) do
    if r.path == path then
      return r.entity
    end
  end
end

M.actions = {
  entities = {
    desc = 'Entities, attributes and relations',
    impl = function()
      require('java-tools.tools.jpa.actions').panel(root())
    end,
  },
  repository = {
    desc = 'Create a Spring Data repository for an entity',
    impl = function(args)
      require('java-tools.tools.jpa.gen').repository(root(), args[1] or current_entity())
    end,
  },
  dto = {
    desc = 'Create a DTO, record or projection from an entity',
    impl = function(args)
      require('java-tools.tools.jpa.gen').dto(root(), args[1] or current_entity())
    end,
  },
  ddl = {
    desc = 'Show the CREATE TABLE of an entity',
    impl = function(args)
      require('java-tools.tools.jpa.gen').ddl(root(), args[1] or current_entity())
    end,
  },
  entity = {
    desc = 'Create an entity from a table of the migrations',
    impl = function(args)
      require('java-tools.tools.jpa.gen').entity(root(), args[1])
    end,
  },
  run = {
    desc = 'Run the JPQL or derived query method under the cursor',
    impl = function()
      require('java-tools.tools.jpa.console').run()
    end,
  },
  ['sql-log'] = {
    desc = 'Log the SQL of a running app and flag N+1 selects',
    impl = function()
      require('java-tools.tools.jpa.console.sqllog').open(root())
    end,
  },
  ['goto'] = {
    desc = 'Jump between entity, repository, table and migrations',
    impl = function()
      require('java-tools.tools.jpa.actions').goto_related(root())
    end,
    ft = { 'java', 'sql' },
  },
}

M.keys = {
  { 'pe', 'entities' },
  { 'pr', 'repository' },
  { 'pd', 'dto' },
  { 'pD', 'ddl' },
  { 'pt', 'entity' },
  { 'pg', 'goto', ft = { 'java', 'sql' } },
  { 'pq', 'run' },
  { 'pl', 'sql-log' },
}

M.server = {
  filetypes = { 'java', 'jproperties', 'yaml' },
  trigger_characters = { '.', ' ', ':' },
  completion = function(ctx)
    return provider().completion(ctx)
  end,
  diagnostics = function(ctx)
    return provider().diagnostics(ctx)
  end,
  hover = function(ctx)
    return provider().hover(ctx)
  end,
  definition = function(ctx)
    return provider().definition(ctx)
  end,
  code_actions = function(ctx, range)
    return provider().code_actions(ctx, range)
  end,
  commands = {
    ['java-tools.jpa.repository'] = function(args)
      return provider().commands['java-tools.jpa.repository'](args)
    end,
    ['java-tools.jpa.dto'] = function(args)
      return provider().commands['java-tools.jpa.dto'](args)
    end,
    ['java-tools.jpa.ddl'] = function(args)
      return provider().commands['java-tools.jpa.ddl'](args)
    end,
  },
}

function M.setup()
  -- Diagnostics follow the index: an entity change re-checks repositories and queries.
  vim.api.nvim_create_autocmd('User', {
    pattern = 'JavaToolsIndex',
    group = vim.api.nvim_create_augroup('java-tools.jpa', { clear = true }),
    callback = function(args)
      require('java-tools.core.server').diagnose_all(args.data and args.data.root)
    end,
  })
end

return M
