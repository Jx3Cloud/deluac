---@mod java-tools.tools.spring.actions.pickers Spring pickers
---
---@brief [[
---Pickers over what the project and the Spring Boot server know: beans, request
---mappings and Spring symbols.
---@brief ]]

local util = require('java-tools.core.util')
local index = require('java-tools.java.index')

local M = {}

---Picker of every bean: stereotypes, @Bean methods and repositories.
---@param root string
function M.beans(root)
  index.ready(root, function()
    local beans = index.model(root).beans
    local width = 0

    for _, b in ipairs(beans) do
      width = math.max(width, #b.name)
    end

    vim.ui.select(beans, {
      prompt = 'Beans',
      format_item = function(b)
        return ('%-' .. width .. 's  %-14s %s'):format(b.name, '@' .. b.kind, b.type)
      end,
    }, function(b)
      if b then
        util.jump(b.path, b.row, b.col)
      end
    end)
  end)
end

---Picker of every request mapping.
---@param root string
function M.endpoints(root)
  index.ready(root, function()
    local mappings = index.model(root).mappings

    if #mappings == 0 then
      util.notify('No request mappings found')
      return
    end

    local width = 0

    for _, m in ipairs(mappings) do
      width = math.max(width, #m.path)
    end

    vim.ui.select(mappings, {
      prompt = 'Endpoints',
      format_item = function(m)
        return ('%-6s %-' .. width .. 's  %s#%s'):format(m.verb, m.path, m.type.name, m.method.name)
      end,
    }, function(m)
      if m then
        util.jump(m.path_file, m.method.row, m.method.col)
      end
    end)
  end)
end

---Spring symbols from the Spring Boot server: annotations, beans, mappings.
---@param query? string `@`, `@+`, `@/` or `@>`
function M.symbols(query)
  local client = require('java-tools.tools.spring.server').client()

  if not client then
    util.warn('The Spring Boot server is not running here')
    return
  end

  local choices = {
    { '@/', 'Request mappings' },
    { '@+', 'Beans' },
    { '@', 'Spring annotations' },
    { '@>', 'Functions' },
  }

  local function run(q)
    vim.lsp.buf.workspace_symbol(q)
  end

  if query then
    run(query)
    return
  end

  vim.ui.select(choices, {
    prompt = 'Spring symbols',
    format_item = function(c)
      return c[1] .. '  ' .. c[2]
    end,
  }, function(c)
    if c then
      run(c[1])
    end
  end)
end

return M
