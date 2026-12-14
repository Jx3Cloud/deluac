---@mod java-tools.tools.spring.beans bean wiring
---
---@brief [[
---Checks every injection point against the beans the project declares, with quick
---fixes, and jumps both ways: from an injection point to the beans that can fill
---it, and from a bean to every place it's injected.
---@brief ]]

local graph_mod = require('java-tools.tools.spring.beans.graph')
local inspect = require('java-tools.tools.spring.beans.inspect')
local util = require('java-tools.core.util')

local M = {}

---@param root string
---@return java-tools.index.Model|nil
local function model(root)
  local idx = require('java-tools.java.index')

  if not idx.is_built(root) then
    idx.get(root)
    return nil
  end

  return idx.model(root)
end

---@param ctx java-tools.server.Ctx
---@return table[]|nil
function M.diagnostics(ctx)
  local m = model(ctx.root)
  return m and inspect.file(m, ctx.path, ctx.lines) or nil
end

---@param ctx java-tools.server.Ctx
---@param range lsp.Range
---@return lsp.CodeAction[]|nil
function M.code_actions(ctx, range)
  local m = model(ctx.root)
  return m and require('java-tools.tools.spring.beans.fixes').actions(ctx, m, range) or nil
end

---@param items { label: string, path: string, row: integer, col: integer }[]
---@param prompt string
local function pick(items, prompt)
  if #items == 0 then
    util.notify('Nothing to show')
    return
  end

  if #items == 1 then
    util.jump(items[1].path, items[1].row, items[1].col)
    return
  end

  vim.ui.select(items, {
    prompt = prompt,
    format_item = function(it)
      return it.label
    end,
  }, function(it)
    if it then
      util.jump(it.path, it.row, it.col)
    end
  end)
end

---From an injection point, the beans that can fill it. From a bean, where it's injected.
---@param root string
function M.navigate(root)
  local m = model(root)

  if not m then
    util.notify('The project index is still building')
    return
  end

  local graph = graph_mod.of(m)
  local path = vim.api.nvim_buf_get_name(0)
  local row = vim.api.nvim_win_get_cursor(0)[1] - 1
  local lines = vim.api.nvim_buf_get_lines(0, 0, -1, false)

  for _, point in ipairs(graph.points) do
    if point.path == path and inspect.position(lines, point) == row then
      local _, cands = graph_mod.resolve(graph, point)

      pick(
        vim.tbl_map(function(b)
          return { label = ('%s  %s (%s)'):format(b.name, b.type, b.kind), path = b.path, row = b.row, col = b.col }
        end, cands),
        'Beans for ' .. point.name
      )

      return
    end
  end

  -- On a bean: the class or @Bean method around the cursor.
  local here

  for _, b in ipairs(graph.beans) do
    if b.path == path and b.row <= row and (not here or b.row > here.row) then
      here = b
    end
  end

  if not here then
    util.notify('No bean or injection point here')
    return
  end

  local uses = {}

  for _, point in ipairs(graph.points) do
    local bean, cands = graph_mod.resolve(graph, point)
    local hits = bean == here or (not bean and vim.list_contains(cands, here))

    if hits then
      local r, c = inspect.position(util.lines(util.file_text(point.path) or ''), point)
      table.insert(
        uses,
        { label = ('%s.%s  (%s)'):format(point.owner, point.name, point.how), path = point.path, row = r, col = c }
      )
    end
  end

  pick(uses, ('Where %s is injected'):format(here.name))
end

return M
