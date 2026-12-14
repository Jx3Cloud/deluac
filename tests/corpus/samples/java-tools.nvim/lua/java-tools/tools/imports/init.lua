---@mod java-tools.tools.imports auto import
---
---@brief [[
---Imports a class as soon as you use it. After you leave insert mode, every name jdtls can't resolve gets its import
---when exactly one class matches. jdtls places it in your import order.
---
---When several classes match, like `List` from java.util and java.awt, the line gets
---a hint and `<prefix>ii` opens a picker of the packages.
---
---Accepting a completion item already imports its class. This covers names you typed
---out in full.
---
---Options (`tools.imports`):
---  `auto`     import unambiguous names on the fly, default true
---  `exclude`  Lua patterns of packages never imported automatically,
---             default { '^java%.awt', '^sun%.', '^com%.sun%.', '^jdk%.internal' }
---@brief ]]

local M = {
  desc = 'Auto import: unambiguous names on the fly, a picker for the rest',
}

M.actions = {
  pick = {
    desc = 'Import the class under the cursor, choosing the package',
    impl = function()
      require('java-tools.tools.imports.impl').pick()
    end,
  },
  all = {
    desc = 'Resolve every missing import in this file',
    impl = function()
      require('java-tools.tools.imports.impl').resolve_all(vim.api.nvim_get_current_buf(), true)
    end,
  },
}

M.keys = {
  { 'ii', 'pick' },
  { 'ia', 'all' },
}

function M.setup()
  if require('java-tools.config.internal').tool('imports').auto == false then
    return
  end

  require('java-tools.tools.imports.impl').watch()
end

return M
