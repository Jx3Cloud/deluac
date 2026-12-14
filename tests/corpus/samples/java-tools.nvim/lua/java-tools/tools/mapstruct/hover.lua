---@mod java-tools.tools.mapstruct.hover how a mapper method fills its target
---
---@brief [[
---Hovering the name of a mapping method lists every target property with where its
---value comes from: the source property of the same name, a `@Mapping`, an expression
---or constant, ignored, or not mapped at all.
---@brief ]]

local mappers = require('java-tools.tools.mapstruct.mappers')
local properties = require('java-tools.java.properties')

local M = {}

---How the target property `name` gets its value.
---@param model java-tools.index.Model
---@param m java-tools.mapstruct.Method
---@param name string
---@return string
local function origin(model, m, name)
  for _, mapping in ipairs(m.mappings) do
    if mapping.target and mapping.target:match('^[^.]*') == name then
      if mapping.ignore then
        return 'ignored'
      elseif mapping.custom then
        return '`@Mapping` with an expression, constant or converter'
      elseif mapping.source then
        return ('`@Mapping` from `%s`'):format(mapping.source)
      end
    end
  end

  if m.implicit then
    for _, s in ipairs(m.sources) do
      if s.entry and properties.find(properties.read(model, s.entry), name) then
        return ('by name from `%s.%s`'):format(s.name, name)
      elseif s.name == name then
        return ('by name from parameter `%s`'):format(s.name)
      end
    end
  end

  return '**unmapped**'
end

---@param ctx java-tools.server.Ctx
---@return string|nil
function M.of(ctx)
  for _, mapper in ipairs(mappers.of(ctx)) do
    for _, m in ipairs(mapper.methods) do
      local node = m.node

      if node.row == ctx.row and ctx.col >= node.col and ctx.col <= node.col + #node.name then
        local model = require('java-tools.java.index').model(ctx.root)
        local params = vim.tbl_map(function(s)
          return s.type .. ' ' .. s.name
        end, m.sources)

        local lines = {
          ('**%s**(%s) maps to `%s`'):format(node.name, table.concat(params, ', '), m.target.type.name),
          '',
          '| Property | Type | Value |',
          '|---|---|---|',
        }

        for _, p in ipairs(properties.write(model, m.target)) do
          lines[#lines + 1] = ('| `%s` | `%s` | %s |'):format(p.name, p.type, origin(model, m, p.name))
        end

        return table.concat(lines, '\n')
      end
    end
  end
end

return M
