---@mod java-tools.tools.jpa.jpql.analyze JPQL query analysis
---
---@brief [[
---Reads a query into its aliases, dotted paths and entity references, and reports names
---that do not exist in the model. It works on partial text, so it can run while typing.
---@brief ]]

local sql = require('java-tools.tools.flyway.schema')
local CLAUSE = require('java-tools.tools.jpa.jpql.data').CLAUSE
local resolve = require('java-tools.tools.jpa.jpql.resolve')

local M = {}

---@class java-tools.jpql.Alias
---@field name string
---@field entity? string Entity class name it stands for.
---@field path? string Path it was joined from, like `u.roles`.
---@field s integer
---@field e integer

---@class java-tools.jpql.Analysis
---@field aliases table<string, java-tools.jpql.Alias> Lowercase alias to alias.
---@field diagnostics { s: integer, e: integer, message: string, severity: integer }[]
---@field paths { s: integer, e: integer, segments: { name: string, s: integer, e: integer }[] }[]
---@field entity_refs { name: string, s: integer, e: integer }[]
---@field tokens java-tools.sql.Token[]

---Analyses a JPQL query.
---@param model java-tools.index.Model
---@param text string
---@return java-tools.jpql.Analysis
function M.analyze(model, text)
  local toks = sql.tokenize(text)
  local a = { aliases = {}, diagnostics = {}, paths = {}, entity_refs = {}, tokens = toks }
  local n = #toks

  local function add_alias(name, tok, entity, path)
    if not CLAUSE[name:upper()] then
      a.aliases[name:lower()] = { name = name, entity = entity, path = path, s = tok.s, e = tok.e }
    end
  end

  -- Reads `x.y.z` starting at toks[i], returns segments and the next index.
  local function path_at(i)
    local segs = { { name = toks[i].v, s = toks[i].s, e = toks[i].e } }
    i = i + 1

    while toks[i] and toks[i].v == '.' and toks[i + 1] and toks[i + 1].t == 'ident' do
      segs[#segs + 1] = { name = toks[i + 1].v, s = toks[i + 1].s, e = toks[i + 1].e }
      i = i + 2
    end

    return segs, i
  end

  -- First pass: range variables (FROM Entity e, UPDATE Entity e, DELETE FROM Entity e) and joins.
  local i = 1

  while i <= n do
    local t = toks[i]
    local u = t.u

    if t.t == 'ident' and (u == 'FROM' or u == 'UPDATE' or u == 'INTO') then
      i = i + 1

      -- Entity [AS] alias (, Entity alias)*
      while toks[i] and toks[i].t == 'ident' and not CLAUSE[toks[i].u] do
        local segs, j = path_at(i)
        local is_path = #segs > 1 and a.aliases[segs[1].name:lower()] ~= nil

        if not is_path then
          local name = table.concat(
            vim.tbl_map(function(s)
              return s.name
            end, segs),
            '.'
          )
          table.insert(a.entity_refs, { name = name, s = segs[1].s, e = segs[#segs].e })

          if toks[j] and toks[j].u == 'AS' then
            j = j + 1
          end

          if toks[j] and toks[j].t == 'ident' and not CLAUSE[toks[j].u] then
            local ent = resolve.entity(model, name)
            add_alias(toks[j].v, toks[j], ent and ent.class or name)
            j = j + 1
          end
        end

        i = j

        if toks[i] and toks[i].v == ',' then
          i = i + 1
        else
          break
        end
      end
    elseif t.t == 'ident' and u == 'JOIN' then
      i = i + 1

      if toks[i] and toks[i].u == 'FETCH' then
        i = i + 1
      end

      if toks[i] and toks[i].t == 'ident' then
        local segs, j = path_at(i)

        if toks[j] and toks[j].u == 'AS' then
          j = j + 1
        end

        local alias_tok = toks[j] and toks[j].t == 'ident' and not CLAUSE[toks[j].u] and toks[j] or nil

        if #segs > 1 then
          table.insert(a.paths, { s = segs[1].s, e = segs[#segs].e, segments = segs, join = true })

          if alias_tok then
            add_alias(alias_tok.v, alias_tok, nil, segs)
            j = j + 1
          end
        else
          -- Entity join (HQL): JOIN Entity e ON ...
          table.insert(a.entity_refs, { name = segs[1].name, s = segs[1].s, e = segs[1].e })

          if alias_tok then
            local ent = resolve.entity(model, segs[1].name)
            add_alias(alias_tok.v, alias_tok, ent and ent.class or segs[1].name)
            j = j + 1
          end
        end

        i = j
      end
    else
      i = i + 1
    end
  end

  -- Join aliases take the entity their path ends at, in order since joins chain.
  for _ = 1, 3 do
    for _, al in pairs(a.aliases) do
      if al.path and not al.entity then
        local names = vim.tbl_map(function(s)
          return s.name
        end, al.path)
        local _, attr = resolve.resolve(model, a, names)

        if attr then
          al.entity = attr.target
        end
      end
    end
  end

  -- Second pass: every other dotted path.
  local known = {}

  for _, p in ipairs(a.paths) do
    known[p.s] = true
  end

  for _, r in ipairs(a.entity_refs) do
    known[r.s] = true
  end

  i = 1

  while i <= n do
    local t = toks[i]

    if
      t.t == 'ident'
      and toks[i + 1]
      and toks[i + 1].v == '.'
      and not known[t.s]
      and (i == 1 or toks[i - 1].v ~= '.')
    then
      local segs, j = path_at(i)

      if #segs > 1 then
        table.insert(a.paths, { s = segs[1].s, e = segs[#segs].e, segments = segs })
      end

      i = j
    else
      i = i + 1
    end
  end

  -- Diagnostics.
  for _, r in ipairs(a.entity_refs) do
    if not resolve.entity(model, r.name) then
      table.insert(a.diagnostics, {
        s = r.s,
        e = r.e,
        severity = 1,
        message = ("Unknown entity '%s'"):format(r.name),
      })
    end
  end

  for _, p in ipairs(a.paths) do
    local names = vim.tbl_map(function(s)
      return s.name
    end, p.segments)
    local first = names[1]

    if a.aliases[first:lower()] or resolve.entity(model, first) then
      local holder, _, bad = resolve.resolve(model, a, names)

      if bad then
        local seg = p.segments[bad]

        if holder then
          table.insert(a.diagnostics, {
            s = seg.s,
            e = seg.e,
            severity = 1,
            message = ("'%s' has no attribute '%s'"):format(holder.name, seg.name),
          })
        else
          local prev = p.segments[bad - 1]
          table.insert(a.diagnostics, {
            s = seg.s,
            e = seg.e,
            severity = 1,
            message = ("Cannot go into '%s': it is not an entity or embeddable"):format(prev and prev.name or first),
          })
        end
      end
    elseif not first:match('^%u') or #a.entity_refs > 0 then
      -- Lowercase roots that aren't aliases are typos of an alias. Capitalised ones may be enum constants.
      if not first:match('^%u') then
        table.insert(a.diagnostics, {
          s = p.segments[1].s,
          e = p.segments[1].e,
          severity = 1,
          message = ("Unknown alias '%s'"):format(first),
        })
      end
    end
  end

  return a
end

return M
