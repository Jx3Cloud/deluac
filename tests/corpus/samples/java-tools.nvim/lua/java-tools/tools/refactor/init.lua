---@mod java-tools.tools.refactor refactorings
---
---@brief [[
---Refactorings through jdtls. With nothing selected, extractions ask
---which expression around the cursor you mean. In visual mode they use the selection.
---
---  `:Java refactor menu`              every refactoring jdtls offers here
---  `:Java refactor rename`            rename the symbol (a class renames its file too)
---  `:Java refactor extractMethod`     extract a method
---  `:Java refactor extractVariable`   extract a local variable
---  `:Java refactor extractVariableAll`  ... and replace every occurrence
---  `:Java refactor extractConstant`   extract a static final constant
---  `:Java refactor extractField`      extract a field
---  `:Java refactor extractInterface`  extract an interface from the class
---  `:Java refactor inline`            inline a variable, method or constant
---  `:Java refactor changeSignature`   edit the method signature in a float, :w applies it
---  `:Java refactor move`              move a class, method or member
---  `:Java refactor introduceParameter`  turn an expression into a method parameter
---  `:Java refactor organizeImports`   organize imports, asking about ambiguous names
---  `:Java refactor safeDelete`        delete the symbol only if nothing uses it, else list the usages
---
---Extract actions take an optional name: `:Java refactor extractMethod computeTotal`.
---@brief ]]

local M = {
  desc = 'Extract, inline, change signature, move, rename and organize imports',
}

local function impl()
  return require('java-tools.tools.refactor.impl')
end

---@param command string
local function extract(command)
  return function(args, opts)
    local buf = vim.api.nvim_get_current_buf()
    local i = impl()
    i.apply(command, buf, i.params(buf, opts), nil, args[1])
  end
end

M.actions = {
  menu = {
    desc = 'Every refactoring for the cursor',
    impl = function(_, opts)
      local buf = vim.api.nvim_get_current_buf()
      local range

      if opts and opts.range == 2 then
        range = { start = { opts.line1, 0 }, ['end'] = { opts.line2, 2 ^ 31 - 1 } }
      end

      vim.lsp.buf.code_action {
        context = { only = { 'refactor' }, diagnostics = {} },
        range = range,
        filter = function(a)
          return a.kind == nil or vim.startswith(a.kind, 'refactor')
        end,
      }

      return buf
    end,
  },
  rename = {
    desc = 'Rename the symbol under the cursor',
    impl = function(args)
      vim.lsp.buf.rename(args[1], { name = 'jdtls' })
    end,
  },
  extractMethod = { desc = 'Extract method', impl = extract('extractMethod') },
  extractVariable = { desc = 'Extract variable', impl = extract('extractVariable') },
  extractVariableAll = { desc = 'Extract variable, all occurrences', impl = extract('extractVariableAllOccurrence') },
  extractConstant = { desc = 'Extract constant', impl = extract('extractConstant') },
  extractField = { desc = 'Extract field', impl = extract('extractField') },
  extractInterface = { desc = 'Extract interface', impl = extract('extractInterface') },
  changeSignature = {
    desc = 'Change method signature',
    impl = function()
      local buf = vim.api.nvim_get_current_buf()
      local i = impl()
      i.apply('changeSignature', buf, i.params(buf))
    end,
  },
  inline = {
    desc = 'Inline variable, method or constant',
    impl = function(_, opts)
      impl().code_action('refactor.inline', nil, opts)
    end,
  },
  introduceParameter = {
    desc = 'Introduce parameter',
    impl = function(_, opts)
      local buf = vim.api.nvim_get_current_buf()
      local i = impl()
      i.apply('introduceParameter', buf, i.params(buf, opts))
    end,
  },
  move = {
    desc = 'Move class, method or member',
    impl = function()
      impl().code_action('refactor.move', nil)
    end,
  },
  safeDelete = {
    desc = 'Delete the symbol under the cursor if nothing uses it, else show the usages',
    impl = function()
      require('java-tools.tools.refactor.safe_delete').run()
    end,
  },
  organizeImports = {
    desc = 'Organize imports',
    impl = function()
      impl().organize_imports(vim.api.nvim_get_current_buf())
    end,
  },
}

M.keys = {
  { 'rr', 'menu', mode = { 'n', 'x' } },
  { 'rn', 'rename' },
  { 'rm', 'extractMethod', mode = { 'n', 'x' } },
  { 'rv', 'extractVariable', mode = { 'n', 'x' } },
  { 'rV', 'extractVariableAll', mode = { 'n', 'x' } },
  { 'rc', 'extractConstant', mode = { 'n', 'x' } },
  { 'rf', 'extractField', mode = { 'n', 'x' } },
  { 'rI', 'extractInterface' },
  { 'ri', 'inline', mode = { 'n', 'x' } },
  { 'rs', 'changeSignature' },
  { 'rM', 'move' },
  { 'rp', 'introduceParameter', mode = { 'n', 'x' } },
  { 'ro', 'organizeImports' },
  { 'rd', 'safeDelete' },
}

M.client_commands = {
  ['java.action.applyRefactoringCommand'] = function(cmd, ctx)
    impl().client_command(cmd, ctx)
  end,
  ['java.action.rename'] = function(cmd, ctx)
    impl().rename_at(cmd, ctx)
  end,
  ['java.action.organizeImports'] = function(_, ctx)
    impl().organize_imports(ctx.bufnr or vim.api.nvim_get_current_buf())
  end,
}

return M
