---@mod java-tools.tools.spring.beans.fixes quick fixes for bean wiring
---
---@brief [[
---For an injection point with several candidates: name one with @Qualifier, or make
---one the @Primary bean. A @Qualifier on a Lombok field also needs Lombok to copy it
---onto the generated constructor, so that fix adds the line to lombok.config.
---@brief ]]

local graph_mod = require('java-tools.tools.spring.beans.graph')
local inspect = require('java-tools.tools.spring.beans.inspect')
local imports = require('java-tools.java.imports')
local lsputil = require('java-tools.java.lsputil')
local util = require('java-tools.core.util')

local M = {}

local QUALIFIER = 'org.springframework.beans.factory.annotation.Qualifier'
local PRIMARY = 'org.springframework.context.annotation.Primary'
local LOMBOK_COPY = 'lombok.copyableAnnotations += ' .. QUALIFIER

---Edits that put @Qualifier("name") on a point.
---@param lines string[]
---@param point java-tools.spring.Point
---@param name string
---@return lsp.TextEdit[]
local function qualifier_edits(lines, point, name)
  local row, col = inspect.position(lines, point)
  local edits = {}

  if point.field then
    local indent = (lines[row + 1] or ''):match('^%s*')
    local at = lsputil.pos(lines, row, 0)
    table.insert(
      edits,
      { range = { start = at, ['end'] = at }, newText = ('%s@Qualifier("%s")\n'):format(indent, name) }
    )
  else
    -- Before the parameter's type: walk back from its name over the type.
    local line = lines[row + 1] or ''
    local s = col

    while s > 0 and line:sub(s, s):match('%s') do
      s = s - 1
    end

    while s > 0 and line:sub(s, s):match('[%w_.<>%[%]?]') do
      s = s - 1
    end

    local at = lsputil.pos(lines, row, s)
    table.insert(edits, { range = { start = at, ['end'] = at }, newText = ('@Qualifier("%s") '):format(name) })
  end

  vim.list_extend(edits, imports.edits(lines, { QUALIFIER }))

  return edits
end

---Edits that mark a bean @Primary, in its own file.
---@param bean java-tools.spring.Bean
---@return lsp.TextEdit[]|nil
local function primary_edits(bean)
  local text = util.file_text(bean.path)

  if not text then
    return nil
  end

  local lines = util.lines(text)
  local row = bean.row

  -- Above the annotations that already sit on the class or method.
  while row > 0 and (lines[row] or ''):match('^%s*@') do
    row = row - 1
  end

  local indent = (lines[row + 1] or ''):match('^%s*')
  local at = lsputil.pos(lines, row, 0)

  local edits = { { range = { start = at, ['end'] = at }, newText = indent .. '@Primary\n' } }

  return vim.list_extend(edits, imports.edits(lines, { PRIMARY }))
end

---A workspace edit that makes Lombok copy @Qualifier onto constructors, when needed.
---@param root string
---@return string|nil path, string|nil text
local function lombok_config(root)
  local path = vim.fs.joinpath(root, 'lombok.config')
  local text = util.read_file(path) or ''

  if text:find(QUALIFIER, 1, true) then
    return nil
  end

  return path, (text ~= '' and not text:match('\n$') and (text .. '\n') or text) .. LOMBOK_COPY .. '\n'
end

---Code actions for ambiguous injection points in the range.
---@param ctx java-tools.server.Ctx
---@param model java-tools.index.Model
---@param range lsp.Range
---@return lsp.CodeAction[]
function M.actions(ctx, model, range)
  local graph = graph_mod.of(model)
  local uri = vim.uri_from_fname(ctx.path)
  local actions = {}

  for _, point in ipairs(graph.points) do
    local row = inspect.position(ctx.lines, point)

    if point.path == ctx.path and row >= range.start.line and row <= range['end'].line and not point.many then
      local bean, cands = graph_mod.resolve(graph, point)

      if not bean and #cands > 1 then
        for _, cand in ipairs(cands) do
          local changes = { [uri] = qualifier_edits(ctx.lines, point, cand.name) }
          local title = ('Inject %s with @Qualifier("%s")'):format(cand.type, cand.name)

          if point.field then
            local cfg, cfg_text = lombok_config(ctx.root)

            if cfg then
              local uri_cfg = vim.uri_from_fname(cfg)
              local existing = util.read_file(cfg)
              local lines = existing and util.lines(existing) or { '' }
              local last = #lines - 1
              changes[uri_cfg] = {
                {
                  range = { start = { line = 0, character = 0 }, ['end'] = lsputil.pos(lines, last, #lines[#lines]) },
                  newText = cfg_text,
                },
              }
              title = title .. ' (and let Lombok copy it)'
            end
          end

          table.insert(actions, { title = title, kind = 'quickfix', edit = { changes = changes } })
        end

        for _, cand in ipairs(cands) do
          local edits = primary_edits(cand)

          if edits then
            table.insert(actions, {
              title = ('Make %s the @Primary %s'):format(cand.name, point.simple),
              kind = 'quickfix',
              edit = { changes = { [vim.uri_from_fname(cand.path)] = edits } },
            })
          end
        end
      end
    end
  end

  return actions
end

return M
