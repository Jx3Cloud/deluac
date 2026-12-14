---@mod java-tools.tools.run.play.lens the Run and Debug code lenses
---
---@brief [[
---Puts "Run" and "Debug" over every main of a Java file, and over a `@SpringBootApplication`
---class on its class line. The lenses come from the entry points `play.mains` finds in the
---scan the other providers share, so a request costs next to nothing. Running one starts it
---at once through `java-tools.tools.run.play`.
---@brief ]]

local lsputil = require('java-tools.java.lsputil')
local mains = require('java-tools.tools.run.play.mains')

local M = {}

M.RUN = 'java-tools.run.play'
M.DEBUG = 'java-tools.run.debug'

M.RUN_TITLE = '▶ Run'
M.DEBUG_TITLE = 'Debug'

---@param ctx java-tools.server.Ctx
---@return lsp.CodeLens[]|nil
function M.code_lens(ctx)
  local out = {}

  for _, m in ipairs(mains.of(ctx)) do
    if not m.blocked then
      -- The lens lines up with the code, not with the name.
      local pos = lsputil.pos(ctx.lines, m.row, (ctx.lines[m.row + 1]:find('%S') or 1) - 1)
      local args = { mains.target(ctx, m) }

      -- Debug sits one column after Run, so a sort by column keeps the order.
      out[#out + 1] = {
        range = { start = pos, ['end'] = pos },
        command = { title = M.RUN_TITLE, command = M.RUN, arguments = args },
      }

      local after = { line = pos.line, character = pos.character + 1 }

      out[#out + 1] = {
        range = { start = after, ['end'] = after },
        command = { title = M.DEBUG_TITLE, command = M.DEBUG, arguments = args },
      }
    end
  end

  return out
end

---The command of a lens: starts its target, running or debugging.
---@param debug boolean
---@return fun(args: java-tools.run.Target[])
function M.command(debug)
  return function(args)
    if type(args[1]) == 'table' then
      require('java-tools.tools.run.play').start(args[1], { debug = debug })
    end
  end
end

return M
