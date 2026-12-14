---@mod java-tools.tools.logging.check.lazy fixes made when they are needed
---
---@brief [[
---A file with a thousand log calls has a thousand fixes, and a diagnostics request wants none
---of their edits. A lazy fix has its title and whether it is part of fixing the whole file
---right away, and builds its edits the first time something reads them.
---@brief ]]

local M = {}

---@param meta { title: string, bulk?: boolean, imports?: string[] }
---@param build fun(): table[] The edits of the fix.
---@return { title: string, bulk?: boolean, imports?: string[], edits: table[] }
function M.fix(meta, build)
  return setmetatable(meta, {
    __index = function(fix, key)
      if key == 'edits' then
        local edits = build()

        rawset(fix, 'edits', edits)

        return edits
      end
    end,
  })
end

return M
