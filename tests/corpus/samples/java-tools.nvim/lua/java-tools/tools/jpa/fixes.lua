---@mod java-tools.tools.jpa.fixes quick fixes for entity diagnostics
---
---@brief [[
---Code actions that edit an entity field: give its column another name, or quote the
---name so Hibernate quotes it in every query.
---@brief ]]

local lsputil = require('java-tools.java.lsputil')
local reserved = require('java-tools.sql.reserved')
local scanner = require('java-tools.java.scanner')
local util = require('java-tools.core.util')

local M = {}

---Text edits that make the field's @Column use `name`, the Java string literal content.
---@param ctx java-tools.server.Ctx
---@param field java-tools.java.Field
---@param name string
---@param namespace string jakarta or javax
---@return lsp.TextEdit[]
local function column_name_edits(ctx, field, name, namespace)
  local starts = scanner.line_starts(ctx.text)
  local column = scanner.find(field.annotations, 'Column')
  local literal = '"' .. name .. '"'

  if column then
    local text = ctx.text:sub(column.s, column.e)
    local value_s, value_e = text:find('name%s*=%s*"[^"]*"')

    if value_s then
      local s = column.s + value_s - 1
      return {
        { range = lsputil.range(starts, ctx.lines, s, s + (value_e - value_s) + 1), newText = 'name = ' .. literal },
      }
    end

    local paren = text:find('(', 1, true)

    if paren then
      local empty = text:match('^%b()', paren) == '()'
      local at = column.s + paren
      return {
        { range = lsputil.range(starts, ctx.lines, at, at), newText = 'name = ' .. literal .. (empty and '' or ', ') },
      }
    end

    local after = column.e + 1
    return { { range = lsputil.range(starts, ctx.lines, after, after), newText = '(name = ' .. literal .. ')' } }
  end

  -- No @Column yet: one goes above the field's first annotation, with its import.
  local first = field.annotations[1]
  local row = first and first.row or field.row
  local indent = (ctx.lines[row + 1] or ''):match('^%s*')
  local at = lsputil.pos(ctx.lines, row, 0)
  local edits = { { range = { start = at, ['end'] = at }, newText = indent .. '@Column(name = ' .. literal .. ')\n' } }

  vim.list_extend(edits, require('java-tools.java.imports').edits(ctx.lines, { namespace .. '.persistence.Column' }))

  return edits
end

---Quick fixes for a reserved-word column in the range.
---@param ctx java-tools.server.Ctx
---@param model java-tools.index.Model
---@param range lsp.Range
---@param dialects string[]
---@return lsp.CodeAction[]
function M.reserved_columns(ctx, model, range, dialects)
  local actions = {}
  local uri = vim.uri_from_fname(ctx.path)
  local namespace = ctx.text:find('javax.persistence', 1, true) and 'javax' or 'jakarta'

  for _, ent in pairs(model.entities) do
    if ent.path == ctx.path then
      for _, attr in ipairs(ent.attributes) do
        local f = attr.field
        local in_range = f and f.row >= range.start.line and f.row <= range['end'].line

        if in_range and attr.column and #reserved.rejected_by(attr.column, dialects) > 0 then
          local renamed = util.snake(ent.type.name) .. '_' .. attr.column

          actions[#actions + 1] = {
            title = ("Rename column '%s' to '%s'"):format(attr.column, renamed),
            kind = 'quickfix',
            isPreferred = true,
            edit = { changes = { [uri] = column_name_edits(ctx, f, renamed, namespace) } },
          }
          actions[#actions + 1] = {
            title = ("Quote column '%s' so every query quotes it"):format(attr.column),
            kind = 'quickfix',
            edit = {
              changes = { [uri] = column_name_edits(ctx, f, reserved.quoted_for_java(attr.column), namespace) },
            },
          }
        end
      end
    end
  end

  return actions
end

return M
