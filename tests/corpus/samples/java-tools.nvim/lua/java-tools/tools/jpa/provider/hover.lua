---@mod java-tools.tools.jpa.provider.hover JPA hover
---
---@brief [[
---The hover text for queries, repository methods and entity class names.
---@brief ]]

local common = require('java-tools.tools.jpa.provider.common')

local model = common.model
local schema = common.schema
local enabled = common.enabled
local query_at = common.query_at
local repo_of = common.repo_of

local M = {}

---@param ctx java-tools.server.Ctx
---@return string|nil
function M.hover(ctx)
  if ctx.filetype ~= 'java' then
    return nil
  end

  -- The word under the cursor.
  local s, e = 1, #ctx.line

  for i = ctx.col + 1, 1, -1 do
    if not ctx.line:sub(i, i):match('[%w_]') then
      s = i + 1
      break
    end

    s = i
  end

  for i = ctx.col + 1, #ctx.line do
    if not ctx.line:sub(i, i):match('[%w_]') then
      e = i - 1
      break
    end
  end

  local word = ctx.line:sub(s, e)

  -- Annotation docs come from the spring tool.
  if ctx.line:sub(s - 1, s - 1) == '@' then
    return nil
  end

  if not enabled(ctx) then
    return nil
  end

  local m = model(ctx)
  local jpql = require('java-tools.tools.jpa.jpql')
  local named = require('java-tools.tools.jpa.named')
  local q, off = query_at(ctx)

  if q and q.kind == 'named-ref' then
    local nq = named.all(m)[q.text]
    return nq and ('**%s** on `%s`\n\n```sql\n%s\n```'):format(nq.name, nq.entity, nq.query) or nil
  end

  if q and not q.native then
    local def = jpql.definition(m, q.text, off)

    if def and def.path then
      for _, ent in pairs(m.entities) do
        if ent.path == def.path and ent.type.row == def.row then
          return ('**%s** → table `%s`\n\n%d attributes'):format(ent.qualified, ent.table, #ent.attributes)
        end

        for _, a in ipairs(ent.attributes) do
          if a.path == def.path and a.field.row == def.row then
            return ('**%s.%s**: `%s`\n\n%s%s'):format(
              ent.class,
              a.name,
              a.type,
              a.column and ('column `' .. a.column .. '`') or '',
              a.relation and ('\n\n@' .. a.relation .. ' → ' .. a.target) or ''
            )
          end
        end
      end
    end

    return nil
  end

  -- Query method name: what it means.
  local repo, ent = repo_of(m, ctx.path)

  if repo and ent and word:match('^%l') then
    local nq = named.for_method(m, ent, word)

    if nq then
      return ('Runs named query **%s**\n\n```sql\n%s\n```'):format(nq.name, nq.query)
    end

    local r = require('java-tools.tools.jpa.derived').check(m, ent, word)

    if r and r.ok then
      local parts = {}

      for _, p in ipairs(r.properties) do
        parts[#parts + 1] = table.concat(
          vim.tbl_map(function(a)
            return a.name
          end, p.path),
          '.'
        )
      end

      return ('**%s** query on `%s`\n\nProperties: %s'):format(r.subject, ent.class, table.concat(parts, ', '))
    end
  end

  -- Entity class name: its table and columns.
  local ent2 = m.entities[word]

  if ent2 then
    local lines = { ('**%s** → table `%s`'):format(ent2.qualified, ent2.table), '' }
    local sch = schema(ctx.root)
    local tbl = sch and sch.tables[ent2.table:lower()]

    if tbl then
      table.insert(lines, ('Defined in `%s`'):format(vim.fs.basename(tbl.origin.file)))
      table.insert(lines, '')
    end

    table.insert(lines, '| attribute | column | type |')
    table.insert(lines, '|---|---|---|')

    for _, a in ipairs(ent2.attributes) do
      table.insert(lines, ('| %s | %s | %s |'):format(a.name, a.column or '', a.type))
    end

    return table.concat(lines, '\n')
  end
end

return M
