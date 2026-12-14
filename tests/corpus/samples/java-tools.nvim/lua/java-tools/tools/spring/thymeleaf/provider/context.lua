---@mod java-tools.tools.spring.thymeleaf.provider.context Thymeleaf template context
---
---@brief [[
---What a template can refer to: the model attributes its controllers add, the variables
---it declares itself, the type of a dotted expression, and whether the tool applies to
---the project.
---@brief ]]

local scanner = require('java-tools.java.scanner')
local types = require('java-tools.tools.spring.thymeleaf.types')
local util = require('java-tools.core.util')

local M = {}

---Controller methods that render a view.
---@param root string
---@param view string
---@return { type: java-tools.java.Type, method: java-tools.java.Method, path: string }[]
function M.controllers_for(root, view)
  local idx = require('java-tools.java.index')
  local m = idx.model(root)
  local out = {}
  local seen = {}

  for _, c in ipairs(m.controllers) do
    for _, meth in ipairs(c.type.methods) do
      for _, r in ipairs(meth.returns) do
        if r:gsub('^/', '') == view and not seen[meth] then
          seen[meth] = true
          out[#out + 1] = { type = c.type, method = meth, path = c.path }
        end
      end
    end
  end

  return out
end

---Model attributes available to a template, with their types when known.
---@param root string
---@param view string
---@return table<string, { type?: string, controller: string, path: string, row: integer }>
function M.model_attributes(root, view)
  local attrs = {}

  for _, c in ipairs(M.controllers_for(root, view)) do
    for _, name in ipairs(c.method.model) do
      attrs[name] = attrs[name]
        or {
          type = types.guess(root, c.method, (c.method.model_exprs or {})[name], c.type, c.path),
          controller = c.type.name .. '#' .. c.method.name,
          path = c.path,
          row = c.method.row,
        }
    end

    -- addObject(owner) without a name: Spring names it after the value's type,
    -- `owner` for an Owner and `ownerList` for a List<Owner>.
    for _, expr in ipairs(c.method.unnamed_model or {}) do
      local ty = types.guess(root, c.method, expr, c.type, c.path)

      if ty then
        local name = scanner.is_collection(ty) and (util.lower_first(scanner.element(ty)) .. 'List')
          or util.lower_first(scanner.simple(ty))

        attrs[name] = attrs[name]
          or { type = ty, controller = c.type.name .. '#' .. c.method.name, path = c.path, row = c.method.row }
      end
    end

    -- @ModelAttribute parameters and methods of the controller.
    for _, p in ipairs(c.method.params) do
      local ma = scanner.find(p.annotations, 'ModelAttribute')

      if ma then
        local name = scanner.arg_string(ma)
          or scanner.arg_string(ma, 'name')
          or util.lower_first(scanner.simple(p.type))
        attrs[name] = attrs[name]
          or { type = p.type, controller = c.type.name .. '#' .. c.method.name, path = c.path, row = c.method.row }
      end
    end

    for _, mm in ipairs(c.type.methods) do
      local ma = scanner.find(mm.annotations, 'ModelAttribute')

      if ma and mm.type then
        local name = scanner.arg_string(ma)
          or scanner.arg_string(ma, 'name')
          or util.lower_first(scanner.simple(mm.type))
        attrs[name] = attrs[name]
          or { type = mm.type, controller = c.type.name .. '#' .. mm.name, path = c.path, row = mm.row }
      end
    end
  end

  return attrs
end

---Variables the template declares above the cursor with th:each and th:with.
---@param lines string[]
---@param row integer
---@return table<string, string> name -> the expression it iterates or equals
function M.template_vars(lines, row)
  local vars = {}

  for r = 1, row + 1 do
    local l = lines[r] or ''

    for v, stat, expr in l:gmatch('th:each="%s*([%w_]+)%s*,?%s*([%w_]*)%s*:%s*%${([^}]*)}') do
      vars[v] = { each = vim.trim(expr) }

      if stat ~= '' then
        vars[stat] = { stat = true }
      end
    end

    for body in l:gmatch('th:with="([^"]*)"') do
      for v, expr in body:gmatch('([%w_]+)%s*=%s*%${([^}]*)}') do
        vars[v] = { with = vim.trim(expr) }
      end
    end

    for expr in l:gmatch('th:object="%${([^}]*)}"') do
      vars['*'] = { with = vim.trim(expr) }
    end
  end

  return vars
end

---Type of a dotted expression like `job.company.name`, or nil.
---@param root string
---@param model table model attributes
---@param vars table template variables
---@param expr string
---@return string|nil
function M.expr_type(root, model, vars, expr, depth)
  depth = depth or 0

  if depth > 5 then
    return nil
  end

  local parts = vim.split(expr, '.', { plain = true })
  local head = table.remove(parts, 1)
  local ty

  if model[head] then
    ty = model[head].type
  elseif vars[head] and vars[head].each then
    local coll = M.expr_type(root, model, vars, vars[head].each, depth + 1)
    ty = coll and scanner.element(coll)
  elseif vars[head] and vars[head].with then
    ty = M.expr_type(root, model, vars, vars[head].with, depth + 1)
  end

  for _, p in ipairs(parts) do
    if not ty then
      return nil
    end

    local found = types.library_property(ty, p)

    for _, prop in ipairs(found and {} or types.properties(root, ty)) do
      if prop.name == p then
        found = prop.type
      end
    end

    ty = found
  end

  return ty
end

---@param ctx java-tools.server.Ctx
---@return boolean
function M.enabled(ctx)
  return require('java-tools.core.project').get(ctx.root).uses.thymeleaf == true
end

return M
