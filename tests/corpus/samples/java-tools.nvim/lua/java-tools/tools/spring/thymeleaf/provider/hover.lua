---@mod java-tools.tools.spring.thymeleaf.provider.hover Thymeleaf hover
---
---@brief [[
---Docs for `th:` attributes, and the type and origin of model attributes in `${...}`.
---@brief ]]

local data = require('java-tools.tools.spring.thymeleaf.provider.data')
local templates = require('java-tools.tools.spring.thymeleaf.provider.templates')
local context = require('java-tools.tools.spring.thymeleaf.provider.context')

local enabled = context.enabled

local M = {}

---@param ctx java-tools.server.Ctx
---@return string|nil
function M.hover(ctx)
  if ctx.filetype ~= 'html' or not enabled(ctx) then
    return nil
  end

  local col = ctx.col + 1

  for s, name, e in ctx.line:gmatch('()(%a+:[%w%-]+)()') do
    if col >= s and col < e and data.ATTR_DOC[name] then
      local docs = '[Thymeleaf docs](https://www.thymeleaf.org/doc/tutorials/3.1/usingthymeleaf.html)'

      return ('**%s**\n\n%s\n\n%s'):format(name, data.ATTR_DOC[name], docs)
    end
  end

  for s, body, e in ctx.line:gmatch('()%${([^}]*)}()') do
    if col >= s and col <= e then
      local view = templates.view_of(ctx.root, ctx.path)
      local model = view and context.model_attributes(ctx.root, view) or {}
      local head = body:match('^%s*([%w_]+)')
      local a = head and model[head]

      if a then
        return ('**%s**: `%s`\n\nAdded by `%s`'):format(head, a.type or '?', a.controller)
      end
    end
  end
end

return M
