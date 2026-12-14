---@mod java-tools.tools.jpa.provider.definition JPA definition
---
---@brief [[
---Jumps from queries, named queries and mapping annotations to the entity, the
---alias or the migration that declares the name.
---@brief ]]

local lsputil = require('java-tools.java.lsputil')
local common = require('java-tools.tools.jpa.provider.common')

local index = common.index
local model = common.model
local schema = common.schema
local enabled = common.enabled
local query_at = common.query_at
local repo_of = common.repo_of

local M = {}

---@param ctx java-tools.server.Ctx
---@return lsp.Location[]|nil
function M.definition(ctx)
  if ctx.filetype ~= 'java' or not enabled(ctx) then
    return nil
  end

  local m = model(ctx)
  local queries = require('java-tools.tools.jpa.queries')
  local named = require('java-tools.tools.jpa.named')
  local q, off, starts = query_at(ctx)

  if q and q.kind == 'named-ref' then
    local nq = named.all(m)[q.text]
    return nq and { lsputil.location(nq.path, nq.row, nq.col) } or nil
  end

  -- A repository method named after a @NamedQuery jumps to it.
  if not q then
    local repo, ent = repo_of(m, ctx.path)
    local word = ctx.line:sub(1, ctx.col + 1):match('([%w_]+)$')
    word = word and (word .. (ctx.line:sub(ctx.col + 2):match('^([%w_]*)') or ''))
    local nq = repo and ent and word and named.for_method(m, ent, word)

    if nq then
      return { lsputil.location(nq.path, nq.row, nq.col) }
    end
  end

  if q and not q.native then
    local def = require('java-tools.tools.jpa.jpql').definition(m, q.text, off)

    if def and def.path then
      return { lsputil.location(def.path, def.row, def.col) }
    elseif def and def.alias then
      local r, c = require('java-tools.java.scanner').rc(starts, queries.to_buffer(q, def.alias.s))
      return { lsputil.location(ctx.path, r, c) }
    end

    return nil
  end

  if q and q.native then
    local s = schema(ctx.root)
    local hit = s and require('java-tools.tools.flyway.sqlcomplete').at(s, q.text, off)

    if hit then
      local o = hit.column and hit.column.origin or hit.table.origin
      return { lsputil.location(o.file, o.row, o.col) }
    end

    return nil
  end

  -- @Table(name = "x"), @Column(name = "y"), @JoinColumn(name = "z") → the migration.
  local str = nil

  for s, v, e in ctx.line:gmatch('()"([^"]*)"()') do
    if ctx.col + 1 >= s and ctx.col + 1 < e then
      str = v
    end
  end

  if str and ctx.line:match('@%s*[%w.]*Table') or (str and ctx.line:match('@%s*[%w.]*Column')) then
    local s = schema(ctx.root)

    if s then
      if ctx.line:match('Table') and s.tables[str:lower()] then
        local o = s.tables[str:lower()].origin
        return { lsputil.location(o.file, o.row, o.col) }
      end

      -- A column: find the table of the entity in this file.
      local file = index().file(ctx.path)

      for _, t in ipairs(file and file.all_types or {}) do
        local ent = m.entities[t.name]
        local tbl = ent and s.tables[ent.table:lower()]
        local col = tbl and tbl.by_name[str:lower()]

        if col then
          -- The last statement that touched it: a rename or type change beats the create.
          local o = col.history[#col.history] or col.origin
          return { lsputil.location(o.file, o.row, o.col) }
        end
      end
    end
  end
end

return M
