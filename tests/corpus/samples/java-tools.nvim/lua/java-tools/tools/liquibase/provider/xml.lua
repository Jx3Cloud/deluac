---@mod java-tools.tools.liquibase.provider.xml completion in XML changelogs

local c = require('java-tools.tools.liquibase.provider.common')
local lsputil = require('java-tools.java.lsputil')
local spec = require('java-tools.tools.liquibase.spec')

local M = {}

---Open elements before `pos`, innermost last.
---@param text string
---@param pos integer
---@return string[]
local function xml_stack(text, pos)
  local stack = {}
  local i = 1

  while i < pos do
    local s, e, close, name, rest = text:find('<(/?)([%w_:%.%-]+)([^>]*)>', i)

    if not s or s >= pos then
      break
    end

    name = name:match(':(.+)$') or name

    if close == '/' then
      for k = #stack, 1, -1 do
        if stack[k] == name then
          for _ = #stack, k, -1 do
            stack[#stack] = nil
          end

          break
        end
      end
    elseif rest:sub(-1) ~= '/' then
      stack[#stack + 1] = name
    end

    i = e + 1
  end

  return stack
end

---@param ctx java-tools.server.Ctx
function M.completion(ctx)
  local starts = require('java-tools.java.scanner').line_starts(ctx.text)
  local pos = lsputil.cursor_offset(ctx, starts)
  local upto = ctx.text:sub(1, pos - 1)
  local lt = upto:match('.*()<')

  if not lt or upto:find('>', lt, true) then
    return nil
  end

  local tag_text = upto:sub(lt + 1)
  local stack = xml_stack(ctx.text, lt)
  local parent = stack[#stack]
  local s = c.schema(ctx)

  -- `<partial` names an element.
  local ename = tag_text:match('^([%w_]*)$')

  if ename then
    local range = lsputil.range(starts, ctx.lines, pos - #ename, pos)
    local list

    if parent == 'databaseChangeLog' then
      list = spec.TOP
    elseif parent == 'changeSet' then
      list = vim.tbl_keys(spec.CHANGES)
      table.sort(list)
      vim.list_extend(list, { 'comment', 'rollback', 'preConditions' })
    elseif parent and spec.CHANGES[parent] and spec.CHANGES[parent].columns then
      list = { 'column' }
    elseif parent == 'column' then
      list = { 'constraints' }
    else
      return nil
    end

    return c.items(list, c.kinds.Function, range, nil, c.change_doc)
  end

  local tag = tag_text:match('^([%w_:]+)')
  tag = tag and (tag:match(':(.+)$') or tag)

  if not tag then
    return nil
  end

  -- `attr="partial` is a value.
  local attr, value = tag_text:match('([%w_]+)%s*=%s*["\']([^"\']*)$')

  if attr then
    local word = value:match('([%w_.]*)$')
    local range = lsputil.range(starts, ctx.lines, pos - #word, pos)

    if spec.TABLE_ATTRS[attr] then
      return c.items(c.table_names(s), c.kinds.Struct, range)
    end

    if spec.COLUMN_ATTRS[attr] then
      local tname = tag_text:match(spec.COLUMN_ATTRS[attr] .. '%s*=%s*["\']([%w_.]+)')
      return c.items(c.column_names(s, tname), c.kinds.Field, range)
    end

    if tag == 'column' and attr == 'name' and parent and (parent == 'createIndex' or parent == 'update') then
      -- The table is on the enclosing element: find its opening tag.
      local open = upto:match('.*<' .. parent .. '([^>]*)>')
      local tname = open and open:match('tableName%s*=%s*["\']([%w_.]+)')
      return c.items(c.column_names(s, tname), c.kinds.Field, range)
    end

    if attr == 'type' or attr == 'newDataType' or attr == 'columnDataType' then
      return c.items(spec.TYPES, c.kinds.TypeParameter, range)
    end

    return nil
  end

  -- Otherwise an attribute name of the element.
  local word = tag_text:match('%s([%w_]*)$')

  if not word then
    return nil
  end

  local range = lsputil.range(starts, ctx.lines, pos - #word, pos)
  local list

  if spec.CHANGES[tag] then
    list = spec.CHANGES[tag].attrs
  elseif tag == 'column' then
    list = vim.tbl_filter(function(a)
      return a ~= 'constraints'
    end, spec.COLUMN)
  elseif tag == 'constraints' then
    list = spec.CONSTRAINTS
  elseif tag == 'changeSet' then
    list = vim.tbl_filter(function(a)
      return a ~= 'changes' and a ~= 'preConditions' and a ~= 'rollback'
    end, spec.CHANGESET)
  elseif tag == 'include' then
    list = { 'file', 'relativeToChangelogFile', 'context', 'labels' }
  elseif tag == 'includeAll' then
    list = { 'path', 'relativeToChangelogFile', 'errorIfMissingOrEmpty', 'context' }
  else
    return nil
  end

  return c.items(list, c.kinds.Property, range, function(a)
    return a .. '="$1"'
  end)
end

return M
