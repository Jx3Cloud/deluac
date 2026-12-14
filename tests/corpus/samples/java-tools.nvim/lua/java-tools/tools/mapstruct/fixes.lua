---@mod java-tools.tools.mapstruct.fixes quick fixes for the mapper checks
---
---@brief [[
---Turns a problem into code actions: ignore an unmapped target property, map it from a
---source property picked from a list that starts with the closest names, correct a
---misspelled property, qualify a source with its parameter, or choose where a shared
---property name comes from.
---@brief ]]

local compat = require('java-tools.tools.mapstruct.compat')
local imports = require('java-tools.java.imports')
local names = require('java-tools.tools.mapstruct.names')
local properties = require('java-tools.java.properties')

local M = {}

---A `@Mapping` line with the target, and the source or `ignore = true`.
---@param target string
---@param source? string
---@return string
local function mapping_text(target, source)
  if source then
    return ('@Mapping(target = "%s", source = "%s")'):format(target, source)
  end

  return ('@Mapping(target = "%s", ignore = true)'):format(target)
end

---Edits that put lines of `@Mapping` above a method, and import the annotation.
---@param ctx java-tools.server.Ctx
---@param node java-tools.java.Method
---@param texts string[]
---@return lsp.TextEdit[]
local function insert(ctx, node, texts)
  local row = node.row

  for _, a in ipairs(node.annotations) do
    row = math.min(row, a.row)
  end

  local indent = (ctx.lines[row + 1] or ''):match('^%s*')
  local at = { line = row, character = 0 }

  local lines = vim.tbl_map(function(t)
    return indent .. t .. '\n'
  end, texts)

  local edits = { { range = { start = at, ['end'] = at }, newText = table.concat(lines) } }

  return vim.list_extend(edits, imports.edits(ctx.lines, { 'org.mapstruct.Mapping' }, { root = ctx.root }))
end

---@param p java-tools.mapstruct.Problem
---@return lsp.Diagnostic
local function diagnostic(p)
  return { range = p.range, severity = p.severity, message = p.message, code = p.code, source = 'mapstruct' }
end

---@param ctx java-tools.server.Ctx
---@param p java-tools.mapstruct.Problem
---@param title string
---@param edits lsp.TextEdit[]
---@return lsp.CodeAction
local function action(ctx, p, title, edits)
  return {
    title = title,
    kind = 'quickfix',
    diagnostics = { diagnostic(p) },
    edit = { changes = { [vim.uri_from_fname(ctx.path)] = edits } },
  }
end

---Source properties a target property could be filled from, closest names first.
---@param ctx java-tools.server.Ctx
---@param m java-tools.mapstruct.Method
---@param target java-tools.java.Property
---@return { label: string, source: string }[]
local function candidates(ctx, m, target)
  local model = require('java-tools.java.index').model(ctx.root)
  local out = {}

  for _, s in ipairs(m.sources) do
    for _, p in ipairs(s.entry and properties.read(model, s.entry) or {}) do
      if compat.mappable(model, p, target) then
        local source = #m.sources > 1 and (s.name .. '.' .. p.name) or p.name
        out[#out + 1] = { label = ('%s : %s'):format(source, p.type), source = source, name = p.name }
      end
    end
  end

  return names.rank(target.name, out, function(c)
    return c.name
  end)
end

---Actions for a problem that lists unmapped target properties.
---@param ctx java-tools.server.Ctx
---@param p java-tools.mapstruct.Problem
---@return lsp.CodeAction[]
local function unmapped(ctx, p)
  local out, all = {}, {}

  for _, t in ipairs(p.unmapped) do
    local line = mapping_text(t.name)
    all[#all + 1] = line
    out[#out + 1] = action(ctx, p, ('Ignore target property `%s`'):format(t.name), insert(ctx, p.method.node, { line }))

    local picks = {}

    for _, c in ipairs(candidates(ctx, p.method, t)) do
      picks[#picks + 1] = { label = c.label, edits = insert(ctx, p.method.node, { mapping_text(t.name, c.source) }) }
    end

    if #picks > 0 then
      local fix = action(ctx, p, ('Map target property `%s` from a source property...'):format(t.name), {})
      fix.edit = nil
      local args = { vim.uri_from_fname(ctx.path), t.name, picks }
      fix.command = { title = 'Map', command = 'java-tools.mapstruct.map', arguments = args }
      out[#out + 1] = fix
    end
  end

  if #all > 1 then
    local title = ('Ignore all %d unmapped target properties'):format(#all)
    table.insert(out, 1, action(ctx, p, title, insert(ctx, p.method.node, all)))
  end

  return out
end

---Actions for a problem with a name to correct, or a source to qualify.
---@param ctx java-tools.server.Ctx
---@param p java-tools.mapstruct.Problem
---@return lsp.CodeAction[]
local function rename(ctx, p)
  return vim.tbl_map(function(to)
    return action(ctx, p, ('Change to `%s`'):format(to), { { range = p.rename.range, newText = to } })
  end, p.rename.to)
end

---Actions for a name that several sources share.
---@param ctx java-tools.server.Ctx
---@param p java-tools.mapstruct.Problem
---@return lsp.CodeAction[]
local function ambiguous(ctx, p)
  return vim.tbl_map(function(c)
    local edits = insert(ctx, p.method.node, { mapping_text(p.property, c.source) })

    return action(ctx, p, ('Map `%s` from `%s`'):format(p.property, c.name), edits)
  end, p.choices)
end

---Quick fixes of the problems that touch the range.
---@param ctx java-tools.server.Ctx
---@param range lsp.Range
---@param problems java-tools.mapstruct.Problem[]
---@return lsp.CodeAction[]
function M.actions(ctx, range, problems)
  local lsputil = require('java-tools.java.lsputil')
  local out = {}

  for _, p in ipairs(problems) do
    if lsputil.overlaps(p.range, range) then
      if p.unmapped then
        vim.list_extend(out, unmapped(ctx, p))
      elseif p.rename then
        vim.list_extend(out, rename(ctx, p))
      elseif p.choices then
        vim.list_extend(out, ambiguous(ctx, p))
      end
    end
  end

  return out
end

---Lets the user pick a source property for a target and applies the edit of the pick.
---@param args { [1]: string, [2]: string, [3]: { label: string, edits: lsp.TextEdit[] }[] }
function M.pick(args)
  local buf = vim.uri_to_bufnr(args[1])

  vim.schedule(function()
    vim.ui.select(args[3], {
      prompt = ('Map `%s` from'):format(args[2]),
      format_item = function(c)
        return c.label
      end,
    }, function(choice)
      if choice then
        vim.lsp.util.apply_text_edits(choice.edits, buf, 'utf-16')
      end
    end)
  end)
end

return M
