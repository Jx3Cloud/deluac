---@mod java-tools.tools.generate.prompts.object prompts for the members of an object
---
---@brief [[
---The `toString()`, `equals()` and `hashCode()` and constructor prompts: jdtls lists what it
---can generate, the user ticks fields, and jdtls sends back the edit.
---@brief ]]

local async = require('java-tools.core.async')
local support = require('java-tools.tools.generate.prompts.support')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

function M.to_string(cmd, ctx)
  local params, buf, client = support.context(cmd, ctx)

  if not client then
    return
  end

  async.run(function()
    local err, status = async.request(client, 'java/checkToStringStatus', params, buf)

    if err then
      return support.report('toString', err)
    end

    if not status then
      return
    end

    if status.exists and not ui.confirm(("toString() already exists in '%s'. Replace it?"):format(status.type)) then
      return
    end

    -- jdtls also lists getters and inherited methods. Start with plain fields checked.
    local fields = ui.pick_many(status.fields or {}, 'Members in toString()', support.field_label, function(f)
      if f.isSelected ~= nil then
        return f.isSelected
      end

      return not f.name:find('(', 1, true)
    end)

    if not fields then
      return
    end

    local e2, edit = async.request(client, 'java/generateToString', { context = params, fields = fields }, buf)

    if e2 then
      return support.report('toString', e2)
    end

    support.apply(edit)
  end)
end

function M.hash_code_equals(cmd, ctx)
  local params, buf, client = support.context(cmd, ctx)

  if not client then
    return
  end

  async.run(function()
    local err, status = async.request(client, 'java/checkHashCodeEqualsStatus', params, buf)

    if err then
      return support.report('equals/hashCode', err)
    end

    if not status or not status.fields or #status.fields == 0 then
      util.warn('No fields for equals() and hashCode()')
      return
    end

    local regenerate = false

    if status.existingMethods and #status.existingMethods > 0 then
      if not ui.confirm(table.concat(status.existingMethods, ' and ') .. ' already exist. Replace them?') then
        return
      end

      regenerate = true
    end

    local fields = ui.pick_many(status.fields, 'Fields in equals() and hashCode()', support.field_label, function(f)
      return f.isSelected ~= false
    end)

    if not fields or #fields == 0 then
      return
    end

    local e2, edit = async.request(
      client,
      'java/generateHashCodeEquals',
      { context = params, fields = fields, regenerate = regenerate },
      buf
    )

    if e2 then
      return support.report('equals/hashCode', e2)
    end

    support.apply(edit)
  end)
end

function M.constructors(cmd, ctx)
  local params, buf, client = support.context(cmd, ctx)

  if not client then
    return
  end

  async.run(function()
    local err, status = async.request(client, 'java/checkConstructorsStatus', params, buf)

    if err then
      return support.report('Constructors', err)
    end

    if not status or not status.constructors or #status.constructors == 0 then
      util.warn('No constructors to generate')
      return
    end

    local constructors = status.constructors

    if #constructors > 1 then
      constructors = ui.pick_many(constructors, 'Super constructors to call', function(c)
        return ('%s(%s)'):format(c.name, table.concat(c.parameters or {}, ', '))
      end, function(c)
        return #(c.parameters or {}) == 0
      end)

      if not constructors or #constructors == 0 then
        return
      end
    end

    local fields = status.fields or {}

    if #fields > 0 then
      fields = ui.pick_many(fields, 'Fields the constructor sets', support.field_label, function(f)
        return f.isSelected ~= false
      end)

      if not fields then
        return
      end
    end

    local e2, edit = async.request(
      client,
      'java/generateConstructors',
      { context = params, constructors = constructors, fields = fields },
      buf
    )

    if e2 then
      return support.report('Constructors', e2)
    end

    support.apply(edit)
  end)
end

return M
