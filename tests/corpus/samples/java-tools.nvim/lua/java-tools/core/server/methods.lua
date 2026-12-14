---@mod java-tools.server.methods requests the in-process server answers
---
---@brief [[
---The handler of each LSP request the in-process server supports, by method name.
---Completion, definition, references, code actions and lenses join the answers of every
---provider. Hover waits for providers that ask other servers.
---@brief ]]

local providers = require('java-tools.core.server.providers')
local context = require('java-tools.core.server.context')

local gather = providers.gather

-- How long hover waits for providers that ask other servers.
local HOVER_WAIT = 1500

---Request handlers, by method.
---@type table<string, fun(params: table): any>
return {
  ['initialize'] = function()
    return {
      capabilities = {
        textDocumentSync = { openClose = true, change = 1, save = { includeText = false } },
        completionProvider = { triggerCharacters = providers.trigger_characters(), resolveProvider = false },
        hoverProvider = true,
        definitionProvider = true,
        referencesProvider = true,
        codeActionProvider = { resolveProvider = false },
        codeLensProvider = { resolveProvider = false },
        executeCommandProvider = { commands = providers.command_ids() },
      },
      serverInfo = { name = require('java-tools.core.server').NAME },
    }
  end,

  ['shutdown'] = function()
    return vim.NIL
  end,

  ['textDocument/completion'] = function(params)
    local ctx = context.of(params.textDocument.uri, params.position)

    if not ctx then
      return {}
    end

    return { isIncomplete = true, items = gather('completion', ctx) }
  end,

  ['textDocument/hover'] = function(params)
    local ctx = context.of(params.textDocument.uri, params.position)

    if not ctx then
      return vim.NIL
    end

    -- A provider answers with markdown, or with a function that calls back with it
    -- later, like one that asks another server first. The reply waits for all of
    -- them, never longer than HOVER_WAIT.
    return {
      later = function(reply)
        local parts = {}
        local pending = 0
        local sent = false

        local function finish()
          if sent then
            return
          end

          sent = true
          local text = {}

          for _, part in ipairs(parts) do
            if part and part ~= '' then
              table.insert(text, part)
            end
          end

          reply(#text > 0 and { contents = { kind = 'markdown', value = table.concat(text, '\n\n---\n\n') } } or nil)
        end

        for _, p in ipairs(providers.providers()) do
          if p.provider.hover and providers.applies(p.provider, ctx.filetype) then
            local ok, md = pcall(p.provider.hover, ctx)
            local slot = #parts + 1
            parts[slot] = false

            if ok and type(md) == 'function' then
              pending = pending + 1
              pcall(md, function(value)
                parts[slot] = value or false
                pending = pending - 1

                if pending == 0 then
                  finish()
                end
              end)
            elseif ok then
              parts[slot] = md or false
            end
          end
        end

        if pending == 0 then
          finish()
        else
          vim.defer_fn(finish, HOVER_WAIT)
        end
      end,
    }
  end,

  ['textDocument/definition'] = function(params)
    local ctx = context.of(params.textDocument.uri, params.position)
    return ctx and gather('definition', ctx) or {}
  end,

  ['textDocument/references'] = function(params)
    local ctx = context.of(params.textDocument.uri, params.position)
    return ctx and gather('references', ctx) or {}
  end,

  ['textDocument/codeAction'] = function(params)
    local ctx = context.of(params.textDocument.uri, params.range.start)
    return ctx and gather('code_actions', ctx, params.range) or {}
  end,

  ['textDocument/codeLens'] = function(params)
    local ctx = context.of(params.textDocument.uri)
    return ctx and gather('code_lens', ctx) or {}
  end,

  ['workspace/executeCommand'] = function(params)
    local res = providers.run_command(params)
    return res == nil and vim.NIL or res
  end,
}
