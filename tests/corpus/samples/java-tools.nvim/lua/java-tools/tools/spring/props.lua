---@mod java-tools.tools.spring.props your own configuration properties
---
---@brief [[
---The Spring Boot server only knows the keys of @ConfigurationProperties classes once
---the configuration processor has written their metadata. These come straight from
---the source, so keys like `app.cors.allowed-origins` complete, hover and jump to their
---field right away.
---@brief ]]

local lsputil = require('java-tools.java.lsputil')

local M = {}

---@param ctx java-tools.server.Ctx
---@return boolean
local function applies(ctx)
  local base = vim.fs.basename(ctx.path)
  return (base:match('^application.*%.properties$') or base:match('^application.*%.ya?ml$')) ~= nil
end

---@param root string
---@return { key: string, field: java-tools.java.Field, type: java-tools.java.Type, path: string }[]
local function keys(root)
  local idx = require('java-tools.java.index')

  if not idx.is_built(root) then
    idx.get(root)
    return {}
  end

  local out = {}

  for _, cp in ipairs(idx.model(root).config_props) do
    for _, k in ipairs(cp.keys) do
      out[#out + 1] = { key = k.key, field = k.field, type = cp.type, path = cp.path }
    end
  end

  return out
end

---Dotted key at a line of a YAML file, from the indentation above.
---@param lines string[]
---@param row integer 0-based
---@return string|nil
local function yaml_key(lines, row)
  local line = lines[row + 1] or ''
  local key = line:match('^%s*([%w%-_]+):')

  if not key then
    return nil
  end

  local parts = { key }
  local indent = #line:match('^(%s*)')

  for r = row, 1, -1 do
    local l = lines[r]
    local ind = #l:match('^(%s*)')
    local k = l:match('^%s*([%w%-_]+):')

    if k and ind < indent then
      table.insert(parts, 1, k)
      indent = ind

      if ind == 0 then
        break
      end
    end
  end

  return table.concat(parts, '.')
end

---@param ctx java-tools.server.Ctx
---@return string|nil
local function key_at(ctx)
  if ctx.filetype == 'yaml' then
    return yaml_key(ctx.lines, ctx.row)
  end

  return ctx.line:match('^%s*([%w%.%-_]+)%s*[=:]')
end

---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.completion(ctx)
  if not applies(ctx) or ctx.filetype ~= 'jproperties' then
    return nil
  end

  local w = ctx.before:match('^%s*([%w%.%-_]*)$')

  if not w then
    return nil
  end

  local range =
    { start = lsputil.pos(ctx.lines, ctx.row, ctx.col - #w), ['end'] = lsputil.pos(ctx.lines, ctx.row, ctx.col) }
  local items = {}

  for _, k in ipairs(keys(ctx.root)) do
    items[#items + 1] = lsputil.item({
      label = k.key,
      kind = vim.lsp.protocol.CompletionItemKind.Property,
      detail = k.field.type,
      doc = ('`%s.%s` in **%s**'):format(k.type.name, k.field.name, k.type.qualified),
      insert = k.key .. '=',
    }, range)
  end

  return items
end

---Your own property at the cursor, when the key belongs to a @ConfigurationProperties class.
---@param ctx java-tools.server.Ctx
---@return { type: string }|nil
function M.own(ctx)
  if not applies(ctx) then
    return nil
  end

  local key = key_at(ctx)

  for _, k in ipairs(key and keys(ctx.root) or {}) do
    if k.key == key then
      return { type = k.field.type }
    end
  end
end

---@param ctx java-tools.server.Ctx
---@return string|nil
function M.hover(ctx)
  if not applies(ctx) then
    return nil
  end

  local key = key_at(ctx)

  for _, k in ipairs(key and keys(ctx.root) or {}) do
    if k.key == key then
      return ('**%s** `%s`\n\nBound to `%s.%s` by @ConfigurationProperties'):format(
        k.key,
        k.field.type,
        k.type.name,
        k.field.name
      )
    end
  end
end

---@param ctx java-tools.server.Ctx
---@return lsp.Location[]|nil
function M.definition(ctx)
  if not applies(ctx) then
    return nil
  end

  local key = key_at(ctx)

  for _, k in ipairs(key and keys(ctx.root) or {}) do
    if k.key == key then
      return { lsputil.location(k.path, k.field.row, k.field.col) }
    end
  end
end

return M
