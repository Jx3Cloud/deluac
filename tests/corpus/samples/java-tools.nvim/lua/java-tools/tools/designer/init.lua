---@mod java-tools.tools.designer JPA entity designer
---
---@brief [[
---A JPA Buddy style designer for one entity at a time: its table, attributes and
---relations on one screen, changed with keys (see |java-tools.tools.designer.form|).
---
---Every change edits the Java source: the field with its annotations and imports,
---and getters and setters unless Lombok writes them. Relations can add the other side
---in the target entity. When the project uses Flyway or Liquibase it offers the
---matching migration or change set right after.
---
---Actions (`:Java designer {action}`):
---  open  Designer for the entity under the cursor, or pick one   <leader>jE
---@brief ]]

local M = {
  desc = 'Entity designer: attributes and relations of a JPA entity, edited with keys',
}

---The entity class of the current buffer, or nil.
---@param model java-tools.index.Model
---@return string|nil
local function entity_here(model)
  local path = vim.fs.normalize(vim.api.nvim_buf_get_name(0))
  local row = vim.api.nvim_win_get_cursor(0)[1] - 1
  local best, any

  for cname, e in pairs(model.entities) do
    if e.path == path and e.kind == 'entity' then
      any = any or cname

      -- The last entity that starts above the cursor, for files with nested classes.
      if e.type.row <= row and (not best or e.type.row > model.entities[best].type.row) then
        best = cname
      end
    end
  end

  return best or any
end

M.actions = {
  open = {
    desc = 'Entity designer for the entity under the cursor, or a picked one',
    impl = function(args)
      local index = require('java-tools.java.index')
      local root = require('java-tools.core.project').root_of(0)

      if not require('java-tools.core.project').get(root).uses.jpa then
        require('java-tools.core.util').warn('This project does not use JPA')
        return
      end

      index.ready(root, function()
        local model = index.model(root)
        local class = args[1] or entity_here(model)

        if class and model.entities[class] then
          require('java-tools.tools.designer.form').open(root, class)
          return
        end

        local names = {}

        for cname, e in pairs(model.entities) do
          if e.kind == 'entity' then
            names[#names + 1] = cname
          end
        end

        table.sort(names)

        vim.ui.select(names, { prompt = 'Entity' }, function(c)
          if c then
            require('java-tools.tools.designer.form').open(root, c)
          end
        end)
      end)
    end,
    complete = function()
      local ok, index = pcall(require, 'java-tools.java.index')

      if not ok then
        return {}
      end

      local model = index.model_of(0)
      local names = vim.tbl_keys(model.entities)
      table.sort(names)

      return names
    end,
  },
}

M.keys = {
  { 'E', 'open' },
}

return M
