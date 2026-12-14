---@mod java-tools.tools.generate code generation
---
---@brief [[
---Code generation through jdtls, with our own builder generator:
---
---  `:Java generate menu`         every generate action jdtls offers here
---  `:Java generate accessors`    getters and setters for the fields you pick
---  `:Java generate getters`      getters only
---  `:Java generate setters`      setters only
---  `:Java generate constructor`  constructors from fields and super constructors
---  `:Java generate toString`     toString() from the fields you pick
---  `:Java generate equals`       equals() and hashCode()
---  `:Java generate delegate`     delegate methods to a field
---  `:Java generate override`     override or implement methods
---  `:Java generate builder`      a builder for this class or record, or @Builder with Lombok
---  `:Java generate new {kind} {name}`  a new file: class, interface, enum, record,
---                                annotation, exception, controller, rest-controller,
---                                service, repository, entity, configuration or test
---  `:Java generate javadoc`      a doc comment skeleton for the method, constructor, class or
---                                record under the cursor, with @param, @return and @throws
---                                to fill in. Java 23 and later write Markdown /// comments.
---  `:Java generate test`         a test for the class in this buffer, shaped by what it is
---                                (@WebMvcTest for controllers, @DataJpaTest for
---                                repositories, Mockito for services, with a @Mock field for each
---                                constructor parameter)
---
---Names for new files: `Foo` goes in the current package, `.web.Foo` below it,
---`com.acme.Foo` anywhere. Lombok projects get Lombok annotations.
---
---Field pickers are checklists: <Space> toggles, `a` toggles all, <CR> accepts.
---@brief ]]

local M = {
  desc = 'Generate constructors, accessors, toString, equals, overrides and new files',
}

local function prompts()
  return require('java-tools.tools.generate.prompts')
end

---Runs a prompt for the cursor (or the visual selection) as if jdtls had offered it.
---@param fn_name string
---@param extra? table merged into the code action params
local function at_cursor(fn_name, extra)
  return function(_, opts)
    local buf = vim.api.nvim_get_current_buf()
    local client = require('java-tools.core.jdtls').client(buf)

    if not client then
      require('java-tools.core.util').warn('jdtls is not running for this buffer')
      return
    end

    local params

    if opts and opts.range == 2 then
      params = vim.lsp.util.make_given_range_params({ opts.line1, 0 }, { opts.line2, 0 }, buf, 'utf-16')
    else
      params = vim.lsp.util.make_range_params(0, 'utf-16')
    end

    params.context = { diagnostics = {}, triggerKind = 1 }
    params = vim.tbl_extend('force', params, extra or {})

    prompts()[fn_name]({ arguments = { params } }, { bufnr = buf, client_id = client.id, params = params })
  end
end

local KINDS = {
  'class',
  'interface',
  'enum',
  'record',
  'annotation',
  'exception',
  'controller',
  'rest-controller',
  'service',
  'repository',
  'entity',
  'configuration',
  'test',
}

M.actions = {
  menu = {
    desc = 'Every generate action for the cursor',
    impl = function()
      vim.lsp.buf.code_action {
        context = { only = { 'source' }, diagnostics = {} },
        filter = function(action)
          local kind = action.kind or ''
          return vim.startswith(kind, 'source.generate') or kind == 'source.overrideMethods'
        end,
      }
    end,
  },
  accessors = { desc = 'Generate getters and setters', impl = at_cursor('accessors', { kind = 2 }) },
  getters = { desc = 'Generate getters', impl = at_cursor('accessors', { kind = 0 }) },
  setters = { desc = 'Generate setters', impl = at_cursor('accessors', { kind = 1 }) },
  constructor = { desc = 'Generate constructors', impl = at_cursor('constructors') },
  toString = { desc = 'Generate toString()', impl = at_cursor('to_string') },
  equals = { desc = 'Generate equals() and hashCode()', impl = at_cursor('hash_code_equals') },
  delegate = { desc = 'Generate delegate methods', impl = at_cursor('delegate_methods') },
  override = { desc = 'Override or implement methods', impl = at_cursor('override_methods') },
  builder = {
    desc = 'Generate a builder',
    impl = function()
      require('java-tools.tools.generate.builder').run()
    end,
  },
  new = {
    desc = 'New Java file like a class, record, controller, entity or test',
    impl = function(args)
      require('java-tools.tools.generate.newfile').create(args[1], args[2])
    end,
    complete = function(_, args)
      if #args <= 1 then
        return KINDS
      end

      return {}
    end,
  },
  javadoc = {
    desc = 'Doc comment skeleton for the declaration under the cursor',
    impl = function()
      require('java-tools.tools.generate.javadoc').run()
    end,
  },
  test = {
    desc = 'New test for the class in this buffer',
    impl = function(args)
      require('java-tools.tools.generate.newfile').create('test', args[1])
    end,
  },
}

M.keys = {
  { 'gg', 'menu', mode = { 'n', 'x' } },
  { 'ga', 'accessors', mode = { 'n', 'x' } },
  { 'gG', 'getters', mode = { 'n', 'x' } },
  { 'gS', 'setters', mode = { 'n', 'x' } },
  { 'gc', 'constructor', mode = { 'n', 'x' } },
  { 'gs', 'toString', mode = { 'n', 'x' } },
  { 'ge', 'equals', mode = { 'n', 'x' } },
  { 'gd', 'delegate' },
  { 'go', 'override' },
  { 'gb', 'builder' },
  { 'gn', 'new' },
  { 'gt', 'test' },
  { 'gj', 'javadoc' },
}

M.server = {
  filetypes = { 'java' },
  code_actions = function(ctx, range)
    local builder = require('java-tools.tools.generate.builder')

    if builder.blocked(builder.type_at(ctx.scan, ctx.text, range.start.line, ctx.starts)) then
      return nil
    end

    return {
      {
        title = 'Generate Builder',
        kind = 'source.generate.builder',
        command = { title = 'Generate Builder', command = 'java-tools.generate.builder' },
      },
    }
  end,
  commands = {
    ['java-tools.generate.builder'] = function()
      vim.schedule(require('java-tools.tools.generate.builder').run)
    end,
  },
}

---Commands jdtls code actions run on the client.
M.client_commands = {
  ['java.action.generateToStringPrompt'] = function(cmd, ctx)
    prompts().to_string(cmd, ctx)
  end,
  ['java.action.hashCodeEqualsPrompt'] = function(cmd, ctx)
    prompts().hash_code_equals(cmd, ctx)
  end,
  ['java.action.generateConstructorsPrompt'] = function(cmd, ctx)
    prompts().constructors(cmd, ctx)
  end,
  ['java.action.generateDelegateMethodsPrompt'] = function(cmd, ctx)
    prompts().delegate_methods(cmd, ctx)
  end,
  ['java.action.overrideMethodsPrompt'] = function(cmd, ctx)
    prompts().override_methods(cmd, ctx)
  end,
  ['java.action.generateAccessorsPrompt'] = function(cmd, ctx)
    prompts().accessors(cmd, ctx)
  end,
  ['java.action.organizeImports.chooseImports'] = function(args)
    return prompts().choose_imports(args)
  end,
  ['java.apply.workspaceEdit'] = function(cmd)
    prompts().apply_workspace_edit(cmd)
  end,
  ['java.show.references'] = function(cmd)
    prompts().show_locations('References')(cmd)
  end,
  ['java.show.implementations'] = function(cmd)
    prompts().show_locations('Implementations')(cmd)
  end,
}

return M
