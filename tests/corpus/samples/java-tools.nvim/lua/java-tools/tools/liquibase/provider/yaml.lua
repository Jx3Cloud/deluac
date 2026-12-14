---@mod java-tools.tools.liquibase.provider.yaml completion in YAML changelogs

local c = require('java-tools.tools.liquibase.provider.common')
local lsputil = require('java-tools.java.lsputil')
local spec = require('java-tools.tools.liquibase.spec')

local M = {}

local function indent_of(line)
  return #(line:match('^%s*'))
end

---The key a YAML line opens, like `createTable` from `  - createTable:`.
local function yaml_key(line)
  return line:match('^%s*%-?%s*([%w_]+):')
end

---The parent key of `row` at an indent below `indent`.
local function yaml_parent(lines, row, indent)
  for r = row - 1, 0, -1 do
    local l = lines[r + 1]

    if l:match('%S') and not l:match('^%s*#') and indent_of(l) < indent then
      -- `- key:` counts at the indent of `key`.
      local dash = l:match('^(%s*%-%s+)')
      local ind = dash and #dash or indent_of(l)

      if ind < indent then
        return yaml_key(l), r
      end
    end
  end
end

---The change the cursor row is in, and the value of an attribute of it.
function M.change(lines, row)
  for r = row, 0, -1 do
    local key = yaml_key(lines[r + 1] or '')

    if key and spec.CHANGES[key] then
      return key, r
    end

    if key == 'changeSet' then
      return nil
    end
  end
end

function M.sibling(lines, from, attr)
  local base = indent_of(lines[from + 1])

  for r = from + 1, math.min(#lines - 1, from + 200) do
    local l = lines[r + 1]

    if l:match('%S') and indent_of(l) <= base and r > from then
      break
    end

    local v = l:match('^%s*%-?%s*' .. attr .. ':%s*["\']?([%w_.]+)')

    if v then
      return v
    end
  end
end

---@param ctx java-tools.server.Ctx
function M.completion(ctx)
  local before = ctx.before
  local s = c.schema(ctx)

  -- A value: `key: partial`.
  local key, partial = before:match('^%s*%-?%s*([%w_]+):%s*["\']?([%w_.,]*)$')

  if key then
    local word = partial:match('([%w_.]*)$')
    local range = {
      start = lsputil.pos(ctx.lines, ctx.row, ctx.col - #word),
      ['end'] = lsputil.pos(ctx.lines, ctx.row, ctx.col),
    }

    if spec.TABLE_ATTRS[key] then
      return c.items(c.table_names(s), c.kinds.Struct, range)
    end

    local change, crow = M.change(ctx.lines, ctx.row)

    if spec.COLUMN_ATTRS[key] and crow then
      return c.items(c.column_names(s, M.sibling(ctx.lines, crow, spec.COLUMN_ATTRS[key])), c.kinds.Field, range)
    end

    if key == 'name' and crow and (change == 'createIndex' or change == 'insert' or change == 'update') then
      return c.items(c.column_names(s, M.sibling(ctx.lines, crow, 'tableName')), c.kinds.Field, range)
    end

    if key == 'type' or key == 'newDataType' or key == 'columnDataType' then
      return c.items(spec.TYPES, c.kinds.TypeParameter, range)
    end

    return nil
  end

  -- A key: `  partial` or `  - partial`.
  local lead, word = before:match('^(%s*%-?%s*)([%w_]*)$')

  if not lead then
    return nil
  end

  local range = {
    start = lsputil.pos(ctx.lines, ctx.row, ctx.col - #word),
    ['end'] = lsputil.pos(ctx.lines, ctx.row, ctx.col),
  }
  local parent = yaml_parent(ctx.lines, ctx.row, #lead)

  local function as_key(k)
    return k .. ': '
  end

  local function as_block(k)
    return k .. ':'
  end

  if parent == 'changes' then
    local names = vim.tbl_keys(spec.CHANGES)
    table.sort(names)
    return c.items(names, c.kinds.Function, range, as_block, c.change_doc)
  elseif parent and spec.CHANGES[parent] then
    local list = vim.deepcopy(spec.CHANGES[parent].attrs)

    if spec.CHANGES[parent].columns then
      list[#list + 1] = 'columns'
    end

    return c.items(list, c.kinds.Property, range, as_key)
  elseif parent == 'column' then
    return c.items(spec.COLUMN, c.kinds.Property, range, as_key)
  elseif parent == 'constraints' then
    return c.items(spec.CONSTRAINTS, c.kinds.Property, range, as_key)
  elseif parent == 'changeSet' then
    return c.items(spec.CHANGESET, c.kinds.Property, range, as_key)
  elseif parent == 'columns' then
    return c.items({ 'column' }, c.kinds.Property, range, as_block)
  elseif parent == 'databaseChangeLog' then
    return c.items(spec.TOP, c.kinds.Module, range, as_block)
  end
end

return M
