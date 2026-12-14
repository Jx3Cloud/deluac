---@mod java-tools.tools.spring.thymeleaf.provider.completion Thymeleaf completion
---
---@brief [[
---Completion inside templates: `th:*` attributes, `${...}` and `*{...}` expressions,
---`#{...}` message keys, `@{...}` URLs and fragment references.
---@brief ]]

local lsputil = require('java-tools.java.lsputil')
local types = require('java-tools.tools.spring.thymeleaf.types')
local data = require('java-tools.tools.spring.thymeleaf.provider.data')
local templates = require('java-tools.tools.spring.thymeleaf.provider.templates')
local context = require('java-tools.tools.spring.thymeleaf.provider.context')

local template_vars = context.template_vars
local expr_type = context.expr_type
local enabled = context.enabled

local M = {}

---Expression context at the cursor in a template line.
---@param before string
---@return string|nil kind, string|nil text Kind is `$`, `*`, `#`, `@` or `~`; text is what follows the brace.
local function expr_context(before)
  local best_pos, kind, text

  for pos, k, t in before:gmatch('()([%$%*#@~]){([^}]*)$') do
    if not best_pos or pos > best_pos then
      best_pos, kind, text = pos, k, t
    end
  end

  return kind, text
end

---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.completion(ctx)
  if ctx.filetype ~= 'html' or not enabled(ctx) then
    return nil
  end

  local kinds = vim.lsp.protocol.CompletionItemKind
  local items = {}
  local function range_for(w)
    return { start = lsputil.pos(ctx.lines, ctx.row, ctx.col - #w), ['end'] = lsputil.pos(ctx.lines, ctx.row, ctx.col) }
  end

  local kind, text = expr_context(ctx.before)

  -- Attribute names: inside a tag, not inside a quoted value.
  if not kind then
    local in_tag = ctx.before:match('<[%w%-:]+[^>]*$')
    local quotes = select(2, (in_tag or ''):gsub('"', ''))

    if in_tag and quotes % 2 == 0 then
      local w = ctx.before:match('[%w:%-]*$')

      for _, a in ipairs(data.ATTRIBUTES) do
        items[#items + 1] = lsputil.item({
          label = a[1],
          kind = kinds.Property,
          doc = a[2],
          insert = a[1]:gsub('%*$', '') .. '="$1"',
          snippet = true,
        }, range_for(w))
      end

      return items
    end

    -- Fragment expressions without ~{ }: th:replace="fragments/x :: y"
    local attr_val = ctx.before:match('th:[%w]+="([^"]*)$')

    if attr_val and ctx.before:match('th:replace="[^"]*$') or (attr_val and ctx.before:match('th:insert="[^"]*$')) then
      kind, text = '~', attr_val
    else
      return nil
    end
  end

  if kind == '$' or kind == '*' then
    local view = templates.view_of(ctx.root, ctx.path)
    local model = view and context.model_attributes(ctx.root, view) or {}
    local vars = template_vars(ctx.lines, ctx.row)
    local chain = text:match('([%w_%.]+)$') or ''
    local dotted = chain:match('^(.*)%.[%w_]*$')
    local w = chain:match('[%w_]*$') or ''

    if kind == '*' and not dotted and vars['*'] then
      dotted = vars['*'].with
    end

    if dotted then
      local ty = expr_type(ctx.root, model, vars, dotted)

      for _, p in ipairs(ty and types.properties(ctx.root, ty) or {}) do
        items[#items + 1] = lsputil.item({ label = p.name, kind = kinds.Field, detail = p.type }, range_for(w))
      end

      return items
    end

    for name, a in pairs(model) do
      items[#items + 1] = lsputil.item({
        label = name,
        kind = kinds.Variable,
        detail = a.type or 'model attribute',
        doc = 'Added by `' .. a.controller .. '`',
      }, range_for(w))
    end

    for name, v in pairs(vars) do
      if name ~= '*' then
        items[#items + 1] = lsputil.item({
          label = name,
          kind = kinds.Variable,
          detail = v.each and ('th:each over ' .. v.each) or (v.stat and 'iteration status' or 'th:with'),
        }, range_for(w))
      end
    end

    for _, u in ipairs(data.UTILITIES) do
      items[#items + 1] = lsputil.item({ label = u, kind = kinds.Module, detail = 'Thymeleaf utility' }, range_for(w))
    end

    for _, k in ipairs { 'param', 'session', 'application', 'request' } do
      items[#items + 1] = lsputil.item({ label = k, kind = kinds.Keyword }, range_for(w))
    end

    return items
  end

  if kind == '#' then
    local w = text:match('[%w_%.%-]*$') or ''

    for _, msg in ipairs(templates.messages(ctx.root)) do
      items[#items + 1] = lsputil.item({ label = msg.key, kind = kinds.Text, detail = msg.value }, range_for(w))
    end

    return items
  end

  if kind == '@' then
    local w = text:match('[^%s(]*$') or ''
    local m = require('java-tools.java.index').model(ctx.root)
    local seen = {}

    for _, mp in ipairs(m.mappings) do
      if not seen[mp.path] then
        seen[mp.path] = true
        items[#items + 1] = lsputil.item({
          label = mp.path,
          kind = kinds.Reference,
          detail = mp.verb .. ' ' .. mp.type.name .. '#' .. mp.method.name,
        }, range_for(w))
      end
    end

    return items
  end

  if kind == '~' then
    local tpl, partial = text:match('^%s*([^:]-)%s*::%s*([%w_%-]*)$')

    if tpl then
      local file = templates.template(ctx.root, vim.trim(tpl))

      for _, f in ipairs(file and templates.fragments(file) or {}) do
        items[#items + 1] = lsputil.item({ label = f.name, kind = kinds.Snippet, detail = f.sig }, range_for(partial))
      end

      return items
    end

    local w = text:match('[%w_/%-]*$') or ''

    for _, v in ipairs(templates.views(ctx.root)) do
      items[#items + 1] = lsputil.item({ label = v, kind = kinds.File }, range_for(w))
    end

    return items
  end
end

return M
