---@mod java-tools.tools.jpa.jpql.complete JPQL completion
---
---@brief [[
---What can come next at a cursor position in a query: attributes after a dot, entity
---names after `FROM`, constructor types after `NEW`, aliases, keywords, functions and
---named parameters.
---@brief ]]

local analyze = require('java-tools.tools.jpa.jpql.analyze')
local data = require('java-tools.tools.jpa.jpql.data')
local resolve = require('java-tools.tools.jpa.jpql.resolve')

local M = {}

local function util_lower(s)
  return s:sub(1, 1):lower() .. s:sub(2)
end

---@class java-tools.jpql.Completion
---@field label string
---@field kind integer LSP CompletionItemKind
---@field detail? string
---@field insert? string
---@field snippet? boolean
---@field doc? string

---Completions at `offset` (the cursor sits before text[offset]).
---@param model java-tools.index.Model
---@param text string
---@param offset integer
---@return java-tools.jpql.Completion[] items, integer word_start offset where the word under the cursor starts
function M.complete(model, text, offset)
  local before = text:sub(1, offset - 1)
  local word = before:match('[%w_$]*$') or ''
  local word_start = offset - #word
  local items = {}
  local kinds = vim.lsp.protocol.CompletionItemKind

  -- Analyse the query with the partial word removed, so a half-typed path doesn't confuse it.
  local a = analyze.analyze(model, text)

  -- Path completion: `alias.attr.` before the word.
  local chain = before:sub(1, word_start - 1):match('([%w_$%.]+)%.$')

  if chain then
    local segs = vim.split(chain, '.', { plain = true })
    local ent

    if #segs == 1 then
      local al = a.aliases[segs[1]:lower()]
      ent = al and al.entity and resolve.entity(model, al.entity) or resolve.entity(model, segs[1])
    else
      local _, attr = resolve.resolve(model, a, segs)
      ent = attr and resolve.entity(model, attr.target)
    end

    if ent then
      for _, attr in ipairs(ent.attributes) do
        if attr.kind ~= 'transient' then
          items[#items + 1] = {
            label = attr.name,
            kind = attr.kind == 'relation' and kinds.Reference or kinds.Field,
            detail = attr.type .. (attr.column and ('  ' .. attr.column) or ''),
            doc = ('%s.%s'):format(ent.class, attr.name)
              .. (attr.relation and ('\n\n@' .. attr.relation .. ' → ' .. attr.target) or ''),
          }
        end
      end
    end

    return items, word_start
  end

  -- What comes before the word decides between entity names and the rest.
  local prev = before:sub(1, word_start - 1):match('([%w_]+)%s*$')
  local prev_u = prev and prev:upper()
  local prev_char = before:sub(1, word_start - 1):match('(%S)%s*$')

  local wants_entity = prev_u == 'FROM'
    or prev_u == 'UPDATE'
    or prev_u == 'INTO'
    or (prev_u == 'JOIN' and word:match('^%u'))
    or (prev_char == ',' and before:upper():match('FROM[^%(]*$') and not before:upper():match('WHERE[^%(]*$'))

  if prev_u == 'NEW' then
    for name, list in pairs(model.types) do
      for _, t in ipairs(list) do
        if t.type.kind == 'record' or name:match('Dto$') or name:match('DTO$') or name:match('View$') then
          items[#items + 1] = {
            label = t.type.qualified,
            kind = kinds.Constructor,
            detail = 'constructor expression',
            insert = t.type.qualified .. '(${1})',
            snippet = true,
          }
        end
      end
    end

    return items, word_start
  end

  if wants_entity then
    for name, ent in pairs(model.entity_names) do
      items[#items + 1] = {
        label = name,
        kind = kinds.Class,
        detail = 'entity → ' .. ent.table,
        insert = name .. ' ' .. (name:sub(1, 1):lower()),
        doc = ent.qualified,
      }
    end

    return items, word_start
  end

  -- An alias is due right after an entity name.
  if prev and resolve.entity(model, prev) and (before:upper():match('FROM%s+[%w_]+%s*$') or prev_u ~= 'AS') then
    local ent = resolve.entity(model, prev)
    local short = ent.class:gsub('%l', '')
    items[#items + 1] = { label = ent.class:sub(1, 1):lower(), kind = kinds.Variable, detail = 'alias' }

    if #short > 1 then
      items[#items + 1] = { label = short:lower(), kind = kinds.Variable, detail = 'alias' }
    end

    items[#items + 1] = { label = util_lower(ent.class), kind = kinds.Variable, detail = 'alias' }

    return items, word_start
  end

  for _, al in pairs(a.aliases) do
    items[#items + 1] = {
      label = al.name,
      kind = kinds.Variable,
      detail = al.entity and ('alias of ' .. al.entity) or 'alias',
    }
  end

  local upper = word == '' or word:match('^%u') ~= nil

  for _, kw in ipairs(data.KEYWORDS) do
    items[#items + 1] = { label = upper and kw or kw:lower(), kind = kinds.Keyword }
  end

  for _, f in ipairs(data.FUNCTIONS) do
    items[#items + 1] = {
      label = upper and f[1] or f[1]:lower(),
      kind = kinds.Function,
      insert = upper and f[2] or f[2]:gsub('^[%u_ ]+', string.lower),
      snippet = true,
      detail = f[3],
    }
  end

  -- Named parameters already used are offered again after `:`.
  if before:sub(word_start - 1, word_start - 1) == ':' then
    items = {}
    local seen = {}

    for p in text:gmatch(':([%a_][%w_]*)') do
      if not seen[p] and p ~= word then
        seen[p] = true
        items[#items + 1] = { label = p, kind = kinds.Variable, detail = 'parameter' }
      end
    end
  end

  return items, word_start
end

return M
