---@mod java-tools.tools.jpa.provider.common JPA provider helpers
---
---@brief [[
---What every JPA language feature needs: the entity model of the project, the migration
---schema, whether the tool applies to the project, how to read query strings, the query
---under the cursor and the repository a file declares.
---@brief ]]

local lsputil = require('java-tools.java.lsputil')
local project = require('java-tools.core.project')

local M = {}

function M.index()
  return require('java-tools.java.index')
end

---@param ctx java-tools.server.Ctx
function M.model(ctx)
  return M.index().model(ctx.root)
end

---@param root string
---@return java-tools.sql.Schema|nil
function M.schema(root)
  local ok, s = pcall(function()
    return require('java-tools.tools.flyway.schema').get(root)
  end)

  return ok and s or nil
end

---JPQL needs JPA. SQL in JDBC calls and Spring Data JDBC needs only JDBC.
---@param ctx java-tools.server.Ctx
function M.enabled(ctx)
  local uses = project.get(ctx.root).uses
  return uses.jpa == true or uses.jdbc == true
end

---How to read the strings of a buffer: in Spring Data JDBC projects @Query holds SQL.
---@param ctx java-tools.server.Ctx
---@return java-tools.jpa.FindOpts
function M.find_opts(ctx)
  local p = project.get(ctx.root)
  return { query_is_sql = not p.uses.jpa and p.text:find('data-jdbc', 1, true) ~= nil }
end

---The query under the cursor, with the line starts of the buffer.
---@param ctx java-tools.server.Ctx
function M.query_at(ctx)
  local queries = require('java-tools.tools.jpa.queries')
  local opts = M.find_opts(ctx)
  local _, starts = queries.of_buffer(ctx.buf, opts)
  local pos = lsputil.cursor_offset(ctx, starts)
  local q, off = queries.at(ctx.buf, pos, opts)

  return q, off, starts, pos
end

---The repository a buffer declares and its entity.
---@param m java-tools.index.Model
---@param path string
---@return table|nil repo, java-tools.index.Entity|nil entity
function M.repo_of(m, path)
  for _, r in ipairs(m.repositories) do
    if r.path == path then
      return r, r.entity and require('java-tools.tools.jpa.jpql').entity(m, r.entity)
    end
  end
end

return M
