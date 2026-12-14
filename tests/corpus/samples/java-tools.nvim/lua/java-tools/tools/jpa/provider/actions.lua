---@mod java-tools.tools.jpa.provider.actions JPA code actions
---
---@brief [[
---The code actions offered on entities, and the commands they run.
---@brief ]]

local project = require('java-tools.core.project')
local common = require('java-tools.tools.jpa.provider.common')

local index = common.index
local model = common.model
local enabled = common.enabled

local M = {}

---@param ctx java-tools.server.Ctx
---@return lsp.CodeAction[]|nil
function M.code_actions(ctx, range)
  if ctx.filetype ~= 'java' or not enabled(ctx) then
    return nil
  end

  local m = model(ctx)
  local file = index().file(ctx.path)
  local dialects = require('java-tools.tools.flyway.schema').dialects(ctx.root)
  local actions = require('java-tools.tools.jpa.fixes').reserved_columns(ctx, m, range, dialects)

  for _, t in ipairs(file and file.all_types or {}) do
    local ent = m.entities[t.name]

    if ent then
      local args = { ctx.root, t.name }
      local has_repo = false

      for _, r in ipairs(m.repositories) do
        if r.entity == t.name then
          has_repo = true
        end
      end

      if not has_repo then
        actions[#actions + 1] = {
          title = 'Create Spring Data repository for ' .. t.name,
          kind = 'source',
          command = { title = 'repository', command = 'java-tools.jpa.repository', arguments = args },
        }
      end

      actions[#actions + 1] = {
        title = 'Create DTO / projection from ' .. t.name,
        kind = 'source',
        command = { title = 'dto', command = 'java-tools.jpa.dto', arguments = args },
      }
      actions[#actions + 1] = {
        title = 'Show DDL of ' .. t.name,
        kind = 'source',
        command = { title = 'ddl', command = 'java-tools.jpa.ddl', arguments = args },
      }

      if project.get(ctx.root).uses.flyway then
        actions[#actions + 1] = {
          title = 'Generate Flyway migration for entity changes',
          kind = 'source',
          command = { title = 'migration', command = 'java-tools.flyway.generate', arguments = { ctx.root } },
        }
      end
    end
  end

  return actions
end

M.commands = {
  ['java-tools.jpa.repository'] = function(args)
    vim.schedule(function()
      require('java-tools.tools.jpa.gen').repository(args[1], args[2])
    end)
  end,
  ['java-tools.jpa.dto'] = function(args)
    vim.schedule(function()
      require('java-tools.tools.jpa.gen').dto(args[1], args[2])
    end)
  end,
  ['java-tools.jpa.ddl'] = function(args)
    vim.schedule(function()
      require('java-tools.tools.jpa.gen').ddl(args[1], args[2])
    end)
  end,
}

return M
