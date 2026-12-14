---@mod java-tools.tools.templates live templates and postfix completion
---
---@brief [[
---Live templates and postfix completion, in your completion menu.
---
---  `sout`, `iter`, `ifn`, `psvm`, `getm`, `test`, `log`, ...  type the abbreviation
---  `expr.nn`, `expr.iter`, `expr.return`, `expr.opt`, ...      type after an expression
---
---Templates only show where they fit: statement ones in method bodies, member ones in
---class bodies, never in strings or comments. Imports they need are added in order.
---
---Your own templates go in `stdpath('config')/java-tools/templates/*.json`, in VS Code
---snippet format. See |java-tools.tools.templates.user|.
---
---  `:Java templates list`  every template and where it applies
---  `:Java templates edit`  open your template file, with an example the first time
---@brief ]]

local M = {
  desc = 'Live templates, postfix completion and your own snippets',
}

M.server = {
  filetypes = { 'java' },
  trigger_characters = { '.' },
  completion = function(ctx)
    return require('java-tools.tools.templates.complete').items(ctx)
  end,
}

M.actions = {
  list = {
    desc = 'Every template and where it applies',
    impl = function()
      local lines = { '# Live templates', '' }

      for _, t in ipairs(require('java-tools.tools.templates.live').LIST) do
        table.insert(lines, ('%-8s %-10s %s'):format(t.prefix, t.where, t.desc))
      end

      vim.list_extend(lines, { '', '# Postfix, after an expression and a dot', '' })

      for _, t in ipairs(require('java-tools.tools.templates.postfix').LIST) do
        table.insert(lines, ('.%-8s %s'):format(t.label, t.desc))
      end

      local user = require('java-tools.tools.templates.user')
      vim.list_extend(lines, { '', '# Yours, from ' .. vim.fn.fnamemodify(user.dir(), ':~'), '' })

      for _, t in ipairs(user.list()) do
        table.insert(lines, ('%-8s %-10s %s'):format(t.prefix, t.where, t.desc))
      end

      require('java-tools.core.util').scratch('java-tools://templates', lines, { filetype = 'markdown' })
    end,
  },
  edit = {
    desc = 'Edit your own templates',
    impl = function()
      require('java-tools.tools.templates.user').edit()
    end,
  },
}

M.keys = {
  { 'gT', 'list' },
  { 'gU', 'edit' },
}

return M
