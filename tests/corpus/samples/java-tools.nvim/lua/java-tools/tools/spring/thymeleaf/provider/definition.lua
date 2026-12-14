---@mod java-tools.tools.spring.thymeleaf.provider.definition Thymeleaf definitions
---
---@brief [[
---Jumps from view names, fragment references, message keys, URLs and model
---attributes to the controller, template or properties file that defines them.
---@brief ]]

local lsputil = require('java-tools.java.lsputil')
local types = require('java-tools.tools.spring.thymeleaf.types')
local templates = require('java-tools.tools.spring.thymeleaf.provider.templates')
local context = require('java-tools.tools.spring.thymeleaf.provider.context')

local template_vars = context.template_vars
local expr_type = context.expr_type
local enabled = context.enabled

local M = {}

---@param ctx java-tools.server.Ctx
---@return lsp.Location[]|nil
function M.definition(ctx)
  if not enabled(ctx) then
    return nil
  end

  local col = ctx.col + 1

  -- In Java: a view name string goes to its template.
  if ctx.filetype == 'java' then
    for s, v, e in ctx.line:gmatch('()"([^"]*)"()') do
      if col > s and col < e then
        local file = templates.template(ctx.root, v)

        if file then
          local frag = v:match('::%s*([%w_%-]+)')

          for _, f in ipairs(frag and templates.fragments(file) or {}) do
            if f.name == frag then
              return { lsputil.location(file, f.row, f.col) }
            end
          end

          return { lsputil.location(file, 0, 0) }
        end
      end
    end

    return nil
  end

  if ctx.filetype ~= 'html' then
    return nil
  end

  -- Fragment references: ~{tpl :: frag} or th:replace="tpl :: frag"
  for s, body, e in ctx.line:gmatch('()th:[%w]+="([^"]*)"()') do
    if col >= s and col <= e then
      local inner = body:match('^~{(.*)}$') or body
      local tpl, frag = inner:match('^%s*([^:]-)%s*::%s*([%w_%-]+)')
      tpl = tpl or (not inner:find('[%$#@*]{') and inner:match('^%s*([%w_/%-]+)%s*$'))

      if tpl then
        local file = templates.template(ctx.root, vim.trim(tpl))

        if file then
          for _, f in ipairs(frag and templates.fragments(file) or {}) do
            if f.name == frag then
              return { lsputil.location(file, f.row, f.col) }
            end
          end

          return { lsputil.location(file, 0, 0) }
        end
      end
    end
  end

  -- #{key}
  for s, key, e in ctx.line:gmatch('()#{([^}(]+)[^}]*}()') do
    if col >= s and col <= e then
      for _, msg in ipairs(templates.messages(ctx.root)) do
        if msg.key == vim.trim(key) then
          return { lsputil.location(msg.path, msg.row, 0) }
        end
      end
    end
  end

  -- @{/url}
  for s, url, e in ctx.line:gmatch('()@{([^}(]+)[^}]*}()') do
    if col >= s and col <= e then
      local m = require('java-tools.java.index').model(ctx.root)
      local out = {}
      local pat = '^' .. url:gsub('[%^%$%(%)%%%.%[%]%*%+%-%?]', '%%%0'):gsub('%%{[^}]*%%}', '[^/]+') .. '$'

      for _, mp in ipairs(m.mappings) do
        local norm = mp.path:gsub('{[^}]*}', 'X')

        if
          mp.path == url
          or norm:match(pat:gsub('%[%^/%]%+', 'X'))
          or mp.path:gsub('{[^}]*}', '{}') == url:gsub('{[^}]*}', '{}')
        then
          out[#out + 1] = lsputil.location(mp.path_file, mp.method.row, mp.method.col)
        end
      end

      return out
    end
  end

  -- ${attr...}: where the controller adds it, or the property.
  for s, body, e in ctx.line:gmatch('()[%$%*]{([^}]*)}()') do
    if col >= s and col <= e then
      local view = templates.view_of(ctx.root, ctx.path)
      local model = view and context.model_attributes(ctx.root, view) or {}
      local vars = template_vars(ctx.lines, ctx.row)

      -- The dotted word under the cursor, cut at the cursor.
      local rel_col = col - s - 1
      local upto = body:sub(1, rel_col):match('([%w_%.]+)$') or ''
      local rest = body:sub(rel_col + 1):match('^([%w_]*)') or ''
      local chain = upto .. rest
      local parts = vim.split(chain, '.', { plain = true })

      if #parts == 1 and model[parts[1]] then
        local a = model[parts[1]]
        return { lsputil.location(a.path, a.row, 0) }
      end

      if #parts > 1 then
        local last = table.remove(parts)
        local ty = expr_type(ctx.root, model, vars, table.concat(parts, '.'))

        for _, p in ipairs(ty and types.properties(ctx.root, ty) or {}) do
          if p.name == last and p.path then
            return { lsputil.location(p.path, p.row, p.col) }
          end
        end
      end
    end
  end
end

return M
