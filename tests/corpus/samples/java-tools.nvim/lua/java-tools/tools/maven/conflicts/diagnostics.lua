---@mod java-tools.tools.maven.conflicts.diagnostics conflict diagnostics
---
---@brief [[
---Puts conflicts on the lines of the build file that declare the dependency pulling
---the losing version, with the hover text and the code actions that fix them.
---@brief ]]

local util = require('java-tools.core.util')

local analysis = require('java-tools.tools.maven.conflicts.analysis')
local semver = require('java-tools.core.version')

local M = {}

---0-based rows of each declared dependency in a build file, by `g:a`.
---@param path string
---@param lines string[]
---@return table<string, integer>
function M.declared_rows(path, lines)
  local rows = {}
  local base = vim.fs.basename(path)

  if base == 'pom.xml' then
    local text = table.concat(lines, '\n')
    local pom = require('java-tools.tools.maven.pom')

    for _, d in ipairs(pom.read(text).deps) do
      if not d.managed then
        rows[d.g .. ':' .. d.a] = util.offset_to_pos(text, d.node.open_s)
      end
    end
  elseif base:match('%.gradle') then
    for _, d in ipairs(require('java-tools.tools.gradle.build').deps(lines)) do
      if d.g then
        rows[d.g .. ':' .. d.a] = d.row
      end
    end
  elseif base:match('%.toml$') then
    for _, l in ipairs(require('java-tools.tools.gradle.toml').catalog(lines).libraries) do
      rows[l.g .. ':' .. l.a] = l.row
    end
  end

  return rows
end

---Markdown that explains a conflict.
---@param c java-tools.Conflict
---@return string
function M.explain(c)
  local out = {}

  if c.kind == 'failed' then
    table.insert(out, ('**%s could not be resolved**'):format(c.id))
  elseif c.kind == 'managed' then
    table.insert(out, ('**%s %s is forced by the BOM**'):format(c.id, c.selected))
  else
    table.insert(out, ('**%s: the build uses %s**'):format(c.id, c.selected))
  end

  table.insert(out, '')

  for _, r in ipairs(c.requests) do
    local via = r.direct and r.direct ~= r.by and r.direct ~= c.id and (' (through ' .. r.direct .. ')') or ''
    table.insert(out, ('- %s asks for %s%s'):format(r.by, r.v, via))
  end

  if c.kind ~= 'failed' then
    table.insert(out, '')
    table.insert(out, 'A library compiled against another version can fail at runtime with')
    table.insert(out, '`NoSuchMethodError` or `ClassNotFoundException`. Code actions pin one version')
    table.insert(out, 'for everyone or exclude the transitive one.')
  end

  return table.concat(out, '\n')
end

---Diagnostics for a build file from the cached analysis.
---@param ctx java-tools.server.Ctx
---@param p java-tools.Project
---@return lsp.Diagnostic[]
function M.diagnostics(ctx, p)
  local conflicts = analysis.get(p, function()
    require('java-tools.core.server').diagnose(ctx.buf)
  end)

  local out = {}

  if not conflicts then
    return out
  end

  local rows = M.declared_rows(ctx.path, ctx.lines)
  local sev = vim.lsp.protocol.DiagnosticSeverity
  local here = M.module_of(p, ctx.path, ctx.lines)

  for _, c in ipairs(conflicts) do
    -- Managed versions are expected with a BOM. Only real disagreements matter, and
    -- only those of the module this build file belongs to.
    if c.kind ~= 'managed' and (c.module == nil or c.module == here) then
      local placed = {}

      local function place(row, msg)
        if row and not placed[row] then
          placed[row] = true
          local line = ctx.lines[row + 1] or ''
          local first = #(line:match('^%s*'))
          table.insert(out, {
            range = { start = { line = row, character = first }, ['end'] = { line = row, character = #line } },
            severity = c.kind == 'failed' and sev.Error or sev.Warning,
            source = 'java-tools',
            code = 'dependency-conflict',
            message = msg,
            data = { id = c.id, module = c.module },
          })
        end
      end

      for _, r in ipairs(c.requests) do
        place(
          rows[r.direct],
          c.kind == 'failed' and ('%s %s could not be resolved'):format(c.id, r.v)
            or ('%s pulls %s %s, but the build uses %s'):format(r.direct, c.id, r.v, c.selected)
        )
      end

      place(
        rows[c.id],
        ('%s: the build uses %s, but %s'):format(
          c.id,
          c.selected,
          table.concat(
            vim.tbl_map(function(r)
              return r.by .. ' wants ' .. r.v
            end, c.requests),
            ', '
          )
        )
      )
    end
  end

  return out
end

---The module a build file belongs to, as conflicts name it.
---@param p java-tools.Project
---@param path string
---@param lines string[]
---@return string|nil
function M.module_of(p, path, lines)
  if p.build == 'maven' then
    return require('java-tools.tools.maven.pom').read(table.concat(lines, '\n')).a
  end

  return require('java-tools.tools.gradle.script').project_of(p.root, path)
end

---Code actions for conflict diagnostics in range.
---@param ctx java-tools.server.Ctx
---@param p java-tools.Project
---@param range lsp.Range
---@return lsp.CodeAction[]
function M.code_actions(ctx, p, range)
  local out = {}
  local seen = {}

  for _, d in ipairs(M.diagnostics(ctx, p)) do
    if d.range.start.line >= range.start.line and d.range.start.line <= range['end'].line and not seen[d.data.id] then
      seen[d.data.id] = true
      local c = analysis.find(p, d.data.id, d.data.module)

      if c then
        local g, a = c.id:match('^([^:]+):(.+)$')
        local versions = { c.selected }

        for _, r in ipairs(c.requests) do
          if not vim.list_contains(versions, r.v) then
            table.insert(versions, r.v)
          end
        end

        table.sort(versions, function(x, y)
          return semver.compare(x, y) > 0
        end)

        for _, v in ipairs(versions) do
          table.insert(out, {
            title = ('Use %s %s everywhere'):format(c.id, v),
            kind = 'quickfix',
            command = {
              title = 'pin',
              command = 'java-tools.deps.pin',
              arguments = { ctx.path, g, a, v },
            },
          })
        end

        for _, r in ipairs(c.requests) do
          if r.direct and r.direct ~= c.id then
            local dg, da = r.direct:match('^([^:]+):(.+)$')

            if p.build == 'maven' then
              table.insert(out, {
                title = ('Exclude %s from %s'):format(c.id, r.direct),
                kind = 'quickfix',
                command = {
                  title = 'exclude',
                  command = 'java-tools.deps.exclude',
                  arguments = { ctx.path, dg, da, g, a },
                },
              })
            end
          end
        end

        if p.build == 'gradle' then
          table.insert(out, {
            title = ('Force %s %s in every configuration'):format(c.id, c.selected),
            kind = 'quickfix',
            command = {
              title = 'force',
              command = 'java-tools.deps.force',
              arguments = { ctx.path, g, a, c.selected },
            },
          })
        end
      end
    end
  end

  return out
end

return M
