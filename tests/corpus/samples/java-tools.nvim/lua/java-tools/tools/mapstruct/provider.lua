---@mod java-tools.tools.mapstruct.provider MapStruct language features
---
---@brief [[
---Joins the pieces for the in-process server: diagnostics and quick fixes from the
---checks, completion and go-to-definition inside `@Mapping`, and hover on mapping
---methods. Nothing runs in a project that does not use MapStruct, or in a file that has
---no mapper.
---@brief ]]

local check = require('java-tools.tools.mapstruct.check')
local fixes = require('java-tools.tools.mapstruct.fixes')
local scanner = require('java-tools.java.scanner')
local sites = require('java-tools.tools.mapstruct.sites')

local M = {}

---Whether the buffer is Java in a MapStruct project and mentions a mapper.
---@param ctx java-tools.server.Ctx
---@return boolean
local function applies(ctx)
  if ctx.filetype ~= 'java' or not ctx.text:find('@Mapper', 1, true) then
    return false
  end

  return require('java-tools.core.project').get(ctx.root).uses.mapstruct == true
end

---@param ctx java-tools.server.Ctx
---@return lsp.Diagnostic[]|nil
function M.diagnostics(ctx)
  if not applies(ctx) then
    return nil
  end

  return vim.tbl_map(function(p)
    return { range = p.range, severity = p.severity, message = p.message, code = p.code, source = 'mapstruct' }
  end, check.of(ctx))
end

---The action that writes a mapper, on the declaration of a class or record that is not one.
---@param ctx java-tools.server.Ctx
---@param range lsp.Range
---@return lsp.CodeAction[]
local function generate(ctx, range)
  local out = {}

  for _, t in ipairs(ctx.scan.all_types) do
    local plain = (t.kind == 'class' or t.kind == 'record') and not scanner.find(t.annotations, 'Mapper')

    if plain and t.row == range.start.line then
      local args = { vim.uri_from_fname(ctx.path), t.row }

      out[#out + 1] = {
        title = 'Generate a mapper for ' .. t.name,
        kind = 'source.generate.mapper',
        command = { title = 'Generate mapper', command = 'java-tools.mapstruct.new', arguments = args },
      }
    end
  end

  return out
end

---@param ctx java-tools.server.Ctx
---@param range lsp.Range
---@return lsp.CodeAction[]|nil
function M.code_actions(ctx, range)
  if ctx.filetype ~= 'java' then
    return nil
  end

  local out = applies(ctx) and fixes.actions(ctx, range, check.of(ctx)) or {}

  return vim.list_extend(out, generate(ctx, range))
end

---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.completion(ctx)
  return applies(ctx) and sites.complete(ctx) or nil
end

---@param ctx java-tools.server.Ctx
---@return lsp.Location[]|nil
function M.definition(ctx)
  return applies(ctx) and sites.definition(ctx) or nil
end

---@param ctx java-tools.server.Ctx
---@return string|nil
function M.hover(ctx)
  return applies(ctx) and require('java-tools.tools.mapstruct.hover').of(ctx) or nil
end

M.commands = {
  ['java-tools.mapstruct.map'] = fixes.pick,
}

return M
