---@mod java-tools.tools.ssr.engine.render replacements

local matcher = require('java-tools.tools.ssr.engine.match')
local template = require('java-tools.tools.ssr.engine.template')

local M = {}

---Fills a replacement template with what each variable matched.
---@param replace string
---@param ctx java-tools.ssr.Ctx
---@param match java-tools.ssr.Match
---@return string
function M.render(replace, ctx, match)
  local plain = template.strip(replace)

  local out = plain:gsub('%$([%a_][%w_]*)%$', function(name)
    local b = match.binds[name]

    if not b then
      return '$' .. name .. '$'
    end

    return matcher.span_text(ctx, b.s, b.e)
  end)

  -- Later lines follow the indentation of the line the match starts on.
  if out:find('\n', 1, true) then
    local s = ctx.toks[match.s].s
    local line_start = s

    while line_start > 1 and ctx.text:sub(line_start - 1, line_start - 1) ~= '\n' do
      line_start = line_start - 1
    end

    local indent = ctx.text:sub(line_start, s - 1):match('^%s*') or ''
    out = out:gsub('\n', '\n' .. indent)
  end

  return out
end

---Applies replacements to a text. Each edit is { s, e, text } with 1-based byte offsets.
---@param text string
---@param edits { s: integer, e: integer, text: string }[]
---@return string
function M.apply(text, edits)
  table.sort(edits, function(a, b)
    return a.s > b.s
  end)

  for _, ed in ipairs(edits) do
    text = text:sub(1, ed.s - 1) .. ed.text .. text:sub(ed.e + 1)
  end

  return text
end

return M
