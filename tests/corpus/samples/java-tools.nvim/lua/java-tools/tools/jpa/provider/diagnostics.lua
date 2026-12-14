---@mod java-tools.tools.jpa.provider.diagnostics JPA diagnostics
---
---@brief [[
---Problems found in JPA code: unknown names in JPQL and native queries, bad Spring Data
---method names, entity mapping checks, and `ddl-auto` values that fight with migrations.
---@brief ]]

local lsputil = require('java-tools.java.lsputil')
local project = require('java-tools.core.project')
local common = require('java-tools.tools.jpa.provider.common')

local index = common.index
local model = common.model
local schema = common.schema
local enabled = common.enabled
local find_opts = common.find_opts
local repo_of = common.repo_of

local M = {}

---What the entity checks read besides the model: the schema of the migrations and the
---database dialects. Only a file that declares an entity, an embeddable or a mapped
---superclass has table and column names to check, and no other file pays for them.
---@param ctx java-tools.server.Ctx
---@param m java-tools.index.Model
---@param file java-tools.java.File
---@param known? java-tools.sql.Schema The schema, when native queries already read it.
---@return { schema?: java-tools.sql.Schema, dialect?: string, dialects?: string[] }
local function mapping_opts(ctx, m, file, known)
  for _, t in ipairs(file.all_types) do
    if m.entities[t.name] or m.embeddables[t.name] or (m.mapped_superclasses and m.mapped_superclasses[t.name]) then
      local flyway_schema = require('java-tools.tools.flyway.schema')

      return {
        schema = known or schema(ctx.root),
        dialect = flyway_schema.dialect(ctx.root),
        dialects = flyway_schema.dialects(ctx.root),
      }
    end
  end

  return {}
end

---@param ctx java-tools.server.Ctx
---@return lsp.Diagnostic[]|nil
function M.diagnostics(ctx)
  if ctx.filetype == 'jproperties' or ctx.filetype == 'yaml' then
    return M.properties_diagnostics(ctx)
  end

  if ctx.filetype ~= 'java' or not enabled(ctx) then
    return nil
  end

  local out = {}
  local m = model(ctx)
  local queries = require('java-tools.tools.jpa.queries')
  local jpql = require('java-tools.tools.jpa.jpql')
  local list, starts = queries.of_buffer(ctx.buf, find_opts(ctx))
  local named = require('java-tools.tools.jpa.named').all(m)
  local s = nil

  for _, q in ipairs(list) do
    if q.kind == 'named-ref' then
      if not named[q.text] then
        out[#out + 1] = {
          range = lsputil.range(starts, ctx.lines, queries.to_buffer(q, 1), queries.to_buffer(q, #q.text + 1)),
          severity = 1,
          message = ("No @NamedQuery called '%s'"):format(q.text),
          source = 'jpql',
        }
      end
    elseif not q.native then
      local a = jpql.analyze(m, q.text)

      for _, d in ipairs(a.diagnostics) do
        out[#out + 1] = {
          range = lsputil.range(starts, ctx.lines, queries.to_buffer(q, d.s), queries.to_buffer(q, d.e + 1)),
          severity = d.severity,
          message = d.message,
          source = 'jpql',
        }
      end
    elseif q.native then
      s = s or schema(ctx.root)

      if s and next(s.tables) then
        -- Unknown tables in native SQL.
        local toks = require('java-tools.tools.flyway.schema').tokenize(q.text)

        for i, t in ipairs(toks) do
          if t.t == 'ident' and (t.u == 'FROM' or t.u == 'JOIN' or t.u == 'UPDATE' or t.u == 'INTO') then
            local nx = toks[i + 1]

            if nx and (nx.t == 'ident' or nx.t == 'quoted') and nx.v ~= '(' and nx.u ~= 'SELECT' then
              local name = nx.v:match('([^.]+)$'):lower()

              if not s.tables[name] then
                out[#out + 1] = {
                  range = lsputil.range(starts, ctx.lines, queries.to_buffer(q, nx.s), queries.to_buffer(q, nx.e + 1)),
                  severity = 2,
                  message = ("Table '%s' is not in the migrations"):format(nx.v),
                  source = 'sql',
                }
              end
            end
          end
        end
      end
    end
  end

  -- Query methods of repositories.
  local file = index().file(ctx.path)
  local repo, ent = repo_of(m, ctx.path)

  if file and repo and ent then
    local derived = require('java-tools.tools.jpa.derived')
    local scanner = require('java-tools.java.scanner')

    for _, meth in ipairs(repo.type.methods) do
      local declared = scanner.find(meth.annotations, 'Query') or scanner.find(meth.annotations, 'NativeQuery')

      -- A method named after a @NamedQuery runs that query, so its name isn't parsed.
      if not declared and not require('java-tools.tools.jpa.named').for_method(m, ent, meth.name) then
        local r = derived.check(m, ent, meth.name)

        for _, p in ipairs(r and r.problems or {}) do
          out[#out + 1] = {
            range = {
              start = lsputil.pos(ctx.lines, meth.row, meth.col + p.s - 1),
              ['end'] = lsputil.pos(ctx.lines, meth.row, meth.col + p.e),
            },
            severity = 1,
            message = p.message,
            source = 'spring-data',
          }
        end
      end
    end
  end

  if file then
    local found = require('java-tools.tools.jpa.inspect').file(m, file, mapping_opts(ctx, m, file, s))
    vim.list_extend(out, lsputil.diagnostics(ctx.lines, found, 'jpa'))
  end

  return out
end

---Flags `ddl-auto` values that fight with Flyway or Liquibase.
---@param ctx java-tools.server.Ctx
---@return lsp.Diagnostic[]|nil
function M.properties_diagnostics(ctx)
  local name = vim.fs.basename(ctx.path)

  if not name:match('^application') then
    return nil
  end

  local p = project.get(ctx.root)

  if not (p.uses.flyway or p.uses.liquibase) then
    return nil
  end

  local out = {}

  for row, line in ipairs(ctx.lines) do
    local value_col, value

    if ctx.filetype == 'jproperties' then
      local s, e, v = line:find('^%s*spring%.jpa%.hibernate%.ddl%-auto%s*[=:]%s*([%w%-]+)')

      if s then
        value, value_col = v, e - #v
      end
    else
      local s, e, v = line:find('^%s*ddl%-auto:%s*([%w%-]+)')

      if s then
        value, value_col = v, e - #v
      end
    end

    if value and (value == 'update' or value == 'create' or value == 'create-drop') then
      out[#out + 1] = {
        range = {
          start = lsputil.pos(ctx.lines, row - 1, value_col),
          ['end'] = lsputil.pos(ctx.lines, row - 1, value_col + #value),
        },
        severity = 2,
        message = (
          'ddl-auto=%s changes the schema behind %s. Use validate or '
          .. 'none, and change the schema with migrations.'
        ):format(value, p.uses.flyway and 'Flyway' or 'Liquibase'),
        source = 'jpa',
      }
    end
  end

  return out
end

return M
