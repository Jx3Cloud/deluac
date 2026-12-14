---@mod java-tools.tools.mapstruct.sites completion and go-to-definition inside @Mapping
---
---@brief [[
---Finds the `target` or `source` string of a `@Mapping` under the cursor, and answers
---with the properties of the type that string is at: completion lists them with their
---types, nested paths included, and go-to-definition jumps to the field or getter of the
---segment under the cursor.
---@brief ]]

local literals = require('java-tools.java.literals')
local lsputil = require('java-tools.java.lsputil')
local mappers = require('java-tools.tools.mapstruct.mappers')
local paths = require('java-tools.tools.mapstruct.paths')
local properties = require('java-tools.java.properties')

local M = {}

-- How many properties completion offers, and how deep nested paths go.
local LIMIT, DEPTH = 300, 2

---@class java-tools.mapstruct.Site
---@field method java-tools.mapstruct.Method
---@field which 'target'|'source'
---@field tokens java-tools.java.Token[]
---@field offset integer Cursor offset in the joined text of the string.

---The `target` or `source` string of a `@Mapping` the cursor is in.
---@param ctx java-tools.server.Ctx
---@return java-tools.mapstruct.Site|nil
function M.at(ctx)
  if not lsputil.maybe_in_string(ctx) or not ctx.text:find('@Mapping', 1, true) then
    return nil
  end

  local pos = lsputil.cursor_offset(ctx, ctx.starts)
  local found = mappers.of(ctx)

  for _, hit in ipairs(literals.annotations(ctx.scan)) do
    local method = hit.ann.name == 'Mapping' and hit.method and mappers.method_of(found, hit.method)

    for _, which in ipairs(method and { 'target', 'source' } or {}) do
      for _, tokens in ipairs(literals.attribute(hit.ann, which)) do
        local offset = literals.offset(tokens, pos)

        if offset then
          return { method = method, which = which, tokens = tokens, offset = offset }
        end
      end
    end
  end
end

---The type a path ends at, as a declaration, or the root of the method for no path.
---@param ctx java-tools.server.Ctx
---@param model java-tools.index.Model
---@param site java-tools.mapstruct.Site
---@param head string
---@return java-tools.java.TypeEntry|nil
local function entry_at(ctx, model, site, head)
  local m = site.method

  if head == '' then
    return site.which == 'target' and m.target or (#m.sources == 1 and m.sources[1].entry or nil)
  end

  local walk = (site.which == 'target' and paths.target or paths.source)(model, m, head)

  if walk.error or walk.unknown or not walk.type then
    return nil
  end

  local last = walk.props[#walk.props]

  return properties.resolve(model, walk.type, last and model.files[last.path] or ctx.scan)
end

---Properties of a type as completion items, with nested paths below them.
---@param model java-tools.index.Model
---@param entry java-tools.java.TypeEntry
---@param site java-tools.mapstruct.Site
---@param range lsp.Range
---@param prefix string Path written before the properties.
---@param depth integer
---@param out lsp.CompletionItem[]
local function expand(model, entry, site, range, prefix, depth, out)
  local list = site.which == 'target' and properties.write(model, entry) or properties.read(model, entry)

  for _, p in ipairs(list) do
    if #out >= LIMIT then
      return
    end

    out[#out + 1] = lsputil.item({
      label = prefix .. p.name,
      kind = vim.lsp.protocol.CompletionItemKind.Field,
      detail = p.type,
      sort = ('%d%s'):format(depth, p.name),
    }, range)

    local inner = depth > 0 and properties.resolve(model, p.type, model.files[p.path])

    if inner then
      expand(model, inner, site, range, prefix .. p.name .. '.', depth - 1, out)
    end
  end
end

---Property names for the string under the cursor, or nil when it is not a mapping name.
---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.complete(ctx)
  local site = M.at(ctx)

  if not site then
    return nil
  end

  local model = require('java-tools.java.index').model(ctx.root)
  local before = literals.text(site.tokens):sub(1, site.offset - 1)
  local head = before:match('^(.*)%.[^.]*$') or ''
  local from = #head + (head == '' and 1 or 2)
  local start = literals.to_buffer(site.tokens, from)
  local range = lsputil.range(ctx.starts, ctx.lines, start, literals.to_buffer(site.tokens, site.offset))
  local out = {}

  if site.which == 'source' and #site.method.sources > 1 and head == '' then
    for _, s in ipairs(site.method.sources) do
      local item = { label = s.name, kind = vim.lsp.protocol.CompletionItemKind.Variable, detail = s.type }
      out[#out + 1] = lsputil.item(item, range)
    end

    return out
  end

  local entry = entry_at(ctx, model, site, head)

  if entry then
    expand(model, entry, site, range, '', head == '' and DEPTH or 0, out)
  end

  return out
end

---The field or getter of the property name under the cursor.
---@param ctx java-tools.server.Ctx
---@return lsp.Location[]|nil
function M.definition(ctx)
  local site = M.at(ctx)

  if not site then
    return nil
  end

  local model = require('java-tools.java.index').model(ctx.root)
  local text = literals.text(site.tokens)

  for i, seg in ipairs(paths.segments(text)) do
    if site.offset >= seg.at and site.offset <= seg.at + #seg.name then
      local owner = entry_at(ctx, model, site, i == 1 and '' or text:sub(1, seg.at - 2))
      local at = owner and properties.locate(model, owner, seg.name)

      return at and { lsputil.location(at.path, at.row, at.col) } or nil
    end
  end
end

return M
