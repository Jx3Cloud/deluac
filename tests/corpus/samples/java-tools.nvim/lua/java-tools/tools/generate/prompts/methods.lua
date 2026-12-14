---@mod java-tools.tools.generate.prompts.methods prompts for methods
---
---@brief [[
---The delegate methods, override methods and getters and setters prompts: jdtls lists the
---candidates, the user picks, and jdtls sends back the edit.
---@brief ]]

local async = require('java-tools.core.async')
local support = require('java-tools.tools.generate.prompts.support')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

function M.delegate_methods(cmd, ctx)
  local params, buf, client = support.context(cmd, ctx)

  if not client then
    return
  end

  async.run(function()
    local err, status = async.request(client, 'java/checkDelegateMethodsStatus', params, buf)

    if err then
      return support.report('Delegate methods', err)
    end

    if not status or not status.delegateFields or #status.delegateFields == 0 then
      util.warn('No fields to delegate to')
      return
    end

    local field = ui.pick_one(status.delegateFields, 'Delegate to', function(f)
      return support.field_label(f.field)
    end, true)

    if not field then
      return
    end

    if #(field.delegateMethods or {}) == 0 then
      util.notify('Every method of ' .. field.field.name .. ' is already delegated')
      return
    end

    local methods = ui.pick_many(field.delegateMethods, 'Methods to delegate', function(m)
      return ('%s(%s)'):format(m.name, table.concat(m.parameters or {}, ', '))
    end, function()
      return false
    end)

    if not methods or #methods == 0 then
      return
    end

    local entries = vim.tbl_map(function(m)
      return { field = field.field, delegateMethod = m }
    end, methods)

    local e2, edit =
      async.request(client, 'java/generateDelegateMethods', { context = params, delegateEntries = entries }, buf)

    if e2 then
      return support.report('Delegate methods', e2)
    end

    support.apply(edit)
  end)
end

function M.override_methods(cmd, ctx)
  local params, buf, client = support.context(cmd, ctx)

  if not client then
    return
  end

  async.run(function()
    local err, result = async.request(client, 'java/listOverridableMethods', params, buf)

    if err then
      return support.report('Override methods', err)
    end

    if not result or not result.methods or #result.methods == 0 then
      util.notify('Nothing to override')
      return
    end

    local methods = ui.pick_many(result.methods, 'Override or implement in ' .. (result.type or ''), function(m)
      return ('%s(%s)  %s'):format(m.name, table.concat(m.parameters or {}, ', '), m.declaringClass or '')
    end, function(m)
      return m.unimplemented == true
    end)

    if not methods or #methods == 0 then
      return
    end

    local e2, edit =
      async.request(client, 'java/addOverridableMethods', { context = params, overridableMethods = methods }, buf)

    if e2 then
      return support.report('Override methods', e2)
    end

    support.apply(edit)
  end)
end

local ACCESSOR_KIND = { [0] = 'getters', [1] = 'setters', [2] = 'getters and setters' }

function M.accessors(cmd, ctx)
  local params, buf, client = support.context(cmd, ctx)

  if not client then
    return
  end

  if params.kind == nil then
    params = vim.tbl_extend('force', params, { kind = 2 })
  end

  async.run(function()
    local err, accessors = async.request(client, 'java/resolveUnimplementedAccessors', params, buf)

    if err then
      return support.report('Getters and setters', err)
    end

    if not accessors or #accessors == 0 then
      util.notify('Every field already has its ' .. ACCESSOR_KIND[params.kind or 2])
      return
    end

    local picked = ui.pick_many(accessors, 'Fields for ' .. ACCESSOR_KIND[params.kind or 2], function(a)
      local what = {}

      if a.generateGetter then
        table.insert(what, 'getter')
      end

      if a.generateSetter then
        table.insert(what, 'setter')
      end

      return ('%s: %s  (%s%s)'):format(
        a.fieldName,
        a.typeName,
        a.isStatic and 'static ' or '',
        table.concat(what, ', ')
      )
    end)

    if not picked or #picked == 0 then
      return
    end

    local e2, edit = async.request(client, 'java/generateAccessors', { context = params, accessors = picked }, buf)

    if e2 then
      return support.report('Getters and setters', e2)
    end

    support.apply(edit)
  end)
end

return M
