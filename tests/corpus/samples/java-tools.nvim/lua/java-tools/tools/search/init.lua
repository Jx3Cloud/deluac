---@mod java-tools.tools.search search and navigation
---
---@brief [[
---Search everywhere, go to class and the hierarchy views. Class and symbol
---search cover your code and every library on the classpath. A library class opens
---as its source jar, or as decompiled code when there is none.
---
---  `:Java search classes {query}?`  live class search, project and libraries
---  `:Java search symbols {query}?`  live symbol search (methods, fields, classes)
---  `:Java search members`           members of this class, inherited ones too
---  `:Java search super`             the method this one overrides
---  `:Java search implementations`   implementations of an interface or method
---  `:Java search supertypes`        type hierarchy up
---  `:Java search subtypes`          type hierarchy down
---  `:Java search callers`           incoming calls
---  `:Java search callees`           outgoing calls
---  `:Java search references`        usages
---
---With Telescope, Snacks or fzf-lua installed the search is live as you type.
---Otherwise it asks for a query and lists the matches with |vim.ui.select|.
---@brief ]]

local M = {
  desc = 'Search classes and symbols in the project and libraries, hierarchies, usages',
}

local function impl()
  return require('java-tools.tools.search.impl')
end

M.actions = {
  classes = {
    desc = 'Go to a class in the project or its libraries',
    impl = function(args)
      impl().live(true, args[1])
    end,
  },
  symbols = {
    desc = 'Go to a symbol in the project or its libraries',
    impl = function(args)
      impl().live(false, args[1])
    end,
  },
  members = {
    desc = 'Members of this class, inherited ones too',
    impl = function()
      impl().members()
    end,
  },
  super = {
    desc = 'Go to the super method',
    impl = function()
      impl().super_implementation()
    end,
  },
  implementations = {
    desc = 'Go to implementations',
    impl = function()
      vim.lsp.buf.implementation()
    end,
  },
  supertypes = {
    desc = 'Type hierarchy: supertypes',
    impl = function()
      vim.lsp.buf.typehierarchy('supertypes')
    end,
  },
  subtypes = {
    desc = 'Type hierarchy: subtypes',
    impl = function()
      vim.lsp.buf.typehierarchy('subtypes')
    end,
  },
  callers = {
    desc = 'Call hierarchy: incoming calls',
    impl = function()
      vim.lsp.buf.incoming_calls()
    end,
  },
  callees = {
    desc = 'Call hierarchy: outgoing calls',
    impl = function()
      vim.lsp.buf.outgoing_calls()
    end,
  },
  references = {
    desc = 'Find usages',
    impl = function()
      vim.lsp.buf.references { includeDeclaration = false }
    end,
  },
}

M.keys = {
  { 'sc', 'classes' },
  { 'ss', 'symbols' },
  { 'sm', 'members' },
  { 'sS', 'super' },
  { 'si', 'implementations' },
  { 'sh', 'supertypes' },
  { 'sH', 'subtypes' },
  { 'sk', 'callers' },
  { 'sK', 'callees' },
  { 'su', 'references' },
}

return M
