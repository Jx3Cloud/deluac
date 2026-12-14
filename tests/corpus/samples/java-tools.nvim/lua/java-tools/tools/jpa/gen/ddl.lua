---@mod java-tools.tools.jpa.gen.ddl DDL viewer
---
---@brief [[
---Shows the CREATE TABLE statements an entity maps to.
---@brief ]]

local async = require('java-tools.core.async')
local util = require('java-tools.core.util')
local files = require('java-tools.tools.jpa.gen.files')

local index = files.index
local pick_entity = files.pick_entity

local M = {}

---@param root string
---@param name? string
function M.ddl(root, name)
  async.run(function()
    local ent = pick_entity(root, name)

    if not ent then
      return
    end

    local diff = require('java-tools.tools.flyway.diff')
    local dialect = require('java-tools.tools.flyway.schema').dialect(root)
    local lines = { ('-- DDL of %s for %s'):format(ent.class, dialect), '' }

    for _, tbl in ipairs(diff.expected(index().model(root), dialect)) do
      if tbl.entity == ent or (tbl.columns[1] and tbl.columns[1].references == ent.table and not tbl.entity) then
        vim.list_extend(lines, diff.create_table(tbl, dialect))
        lines[#lines + 1] = ''
      end
    end

    util.scratch('java-tools://ddl/' .. ent.class, lines, { filetype = 'sql', split = 'botright vnew' })
  end)
end

return M
