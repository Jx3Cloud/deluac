---@mod java-tools.tools.spring.values possible values on hover
---
---@brief [[
---Hovering a key in application.properties or application.yml lists the values it
---takes. They come from what the Spring Boot server would complete after `=` or `:`,
---so enums, metadata hints and booleans from Spring Boot, starters like springdoc and
---any other jar all show up. Your own @ConfigurationProperties enums are read from the
---source, since the server only knows them once the configuration processor ran.
---@brief ]]

local M = {}

-- More than this and the hover stops being readable.
local MAX_VALUES = 24

---Where the value of the key on this line starts, as an LSP position.
---@param ctx java-tools.server.Ctx
---@return lsp.Position|nil
local function value_position(ctx)
  local line = ctx.line
  local sep

  if ctx.filetype == 'yaml' then
    local _, e = line:find('^%s*[%w%-_.]+:%s?')
    sep = e
  else
    local _, e = line:find('^%s*[%w%.%-_%[%]]+%s*[=:]%s*')
    sep = e
  end

  if not sep then
    return nil
  end

  return require('java-tools.java.lsputil').pos(ctx.lines, ctx.row, sep)
end

---@param labels string[]
---@return string
local function format(labels)
  local shown = vim.list_slice(labels, 1, MAX_VALUES)
  local text = table.concat(
    vim.tbl_map(function(v)
      return '`' .. v .. '`'
    end, shown),
    ' · '
  )

  if #labels > MAX_VALUES then
    text = text .. (' and %d more'):format(#labels - MAX_VALUES)
  end

  return '**Values:** ' .. text
end

---Values of one of your own properties, from its Java type.
---@param ctx java-tools.server.Ctx
---@param java_type string
---@return string[]
local function own_values(ctx, java_type)
  local simple = java_type:match('([%w_]+)$') or java_type

  if simple == 'boolean' or simple == 'Boolean' then
    return { 'true', 'false' }
  end

  local model = require('java-tools.java.index').model(ctx.root)

  for _, entry in ipairs(model.types[simple] or {}) do
    if entry.type.kind == 'enum' and #entry.type.constants > 0 then
      return entry.type.constants
    end
  end

  return {}
end

---Hover text for the key under the cursor, through a callback.
---@param ctx java-tools.server.Ctx
---@param own? { type: string } Your own property at the cursor, when it is one.
---@return fun(done: fun(markdown: string|nil))|nil
function M.hover(ctx, own)
  local position = value_position(ctx)

  if not position then
    return nil
  end

  return function(done)
    if own then
      local values = own_values(ctx, own.type)
      done(#values > 0 and format(values) or nil)
      return
    end

    local client = require('java-tools.tools.spring.server').client()

    if not client or not client.attached_buffers[ctx.buf] then
      done(nil)
      return
    end

    local params = {
      textDocument = { uri = vim.uri_from_bufnr(ctx.buf) },
      position = position,
      context = { triggerKind = 1 },
    }

    ---@diagnostic disable-next-line: param-type-mismatch
    local sent = client:request('textDocument/completion', params, function(err, result)
      if err or not result then
        done(nil)
        return
      end

      local labels = {}
      local seen = {}

      local property = vim.lsp.protocol.CompletionItemKind.Property

      for _, item in ipairs(result.items or result) do
        local label = item.label

        -- Keys come back too when the line has no value yet. Only values belong here.
        if label and not seen[label] and item.kind ~= property then
          seen[label] = true
          table.insert(labels, label)
        end
      end

      done(#labels > 0 and format(labels) or nil)
    end, ctx.buf)

    if not sent then
      done(nil)
    end
  end
end

return M
