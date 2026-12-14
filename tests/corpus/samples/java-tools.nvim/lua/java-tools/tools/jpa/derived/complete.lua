---@mod java-tools.tools.jpa.derived.complete completing derived query method names
---
---@brief [[
---Proposes how a half-typed method name can go on.
---@brief ]]

local names = require('java-tools.tools.jpa.derived.names')
local property = require('java-tools.tools.jpa.derived.property')

local M = {}

---How a partial method name can go on.
---@param model java-tools.index.Model
---@param ent java-tools.index.Entity
---@param word string the partial name
---@return { label: string, detail: string }[]
function M.run(model, ent, word)
  local out = {}
  local jpql = require('java-tools.tools.jpa.jpql')

  local function cap(s)
    return s:sub(1, 1):upper() .. s:sub(2)
  end

  local function add(label, detail)
    out[#out + 1] = { label = label, detail = detail }
  end

  -- Before `By`: offer subjects.
  if not word:find('By', 2, true) then
    for _, s in ipairs(names.SUBJECTS) do
      if vim.startswith(s, word) or vim.startswith(word, s) then
        for _, mid in ipairs { '', 'Distinct', 'First', 'Top10', 'All' } do
          if mid ~= 'All' then
            add(s .. mid .. 'By', 'query method')
          end
        end
      end
    end

    return out
  end

  -- Find where the last part starts.
  local last_sep = 0

  for _, sep in ipairs { 'By', 'And', 'Or', 'OrderBy', 'Asc', 'Desc' } do
    local from = 1

    while true do
      local s, e = word:find(sep, from, true)

      if not s then
        break
      end

      local after = word:sub(e + 1, e + 1)

      if after == '' or after:match('%u') then
        if e > last_sep then
          last_sep = e
        end
      end

      from = s + 1
    end
  end

  local head = word:sub(1, last_sep)
  local partial = word:sub(last_sep + 1)
  local in_order = head:find('OrderBy', 1, true) ~= nil

  -- Properties, nested one level through relations.
  local function props(prefix_ent, prefix)
    for _, a in ipairs(prefix_ent.attributes) do
      if a.kind ~= 'transient' then
        local name = prefix .. cap(a.name)

        if vim.startswith(name, partial) then
          add(head .. name, a.type)
        end

        if a.kind == 'relation' or a.kind == 'embedded' then
          local target = jpql.entity(model, a.target)

          if target and prefix == '' and vim.startswith(cap(a.name), partial:sub(1, #a.name)) then
            for _, b in ipairs(target.attributes) do
              local nested = cap(a.name) .. cap(b.name)

              if vim.startswith(nested, partial) and b.kind ~= 'transient' then
                add(head .. nested, a.target .. '.' .. b.name)
              end
            end
          end
        end
      end
    end
  end

  local resolved = partial ~= '' and property.resolve(model, ent, (names.split_operator(partial)))

  if resolved and #partial > 0 then
    local _, op = names.split_operator(partial)

    if in_order then
      add(word .. 'Asc', 'ascending')
      add(word .. 'Desc', 'descending')
    else
      if not op then
        for _, o in ipairs(names.OPERATORS) do
          if not o:match('^Is') and o ~= 'Equals' then
            add(word .. o, 'operator')
          end
        end

        add(word .. 'IgnoreCase', 'operator')
      end

      add(word .. 'And', 'and')
      add(word .. 'Or', 'or')
      add(word .. 'OrderBy', 'order by')
    end
  end

  props(ent, '')

  return out
end

return M
