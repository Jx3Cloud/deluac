---@mod java-tools.tools.maven.conflicts_panel conflicts panel
---
---@brief [[
---Every dependency conflict of the project in a panel, Maven or Gradle.
---
---  <CR>  on a request: go to the dependency that brings it
---  p     pin one version for everyone (pick which)
---  e     exclude the artifact from the dependency under the cursor (Maven)
---  f     force the selected version (Gradle)
---  K     explain
---  <C-r> run the analysis again
---@brief ]]

local conflicts = require('java-tools.tools.maven.conflicts')
local edit = require('java-tools.tools.maven.edit')
local treeview = require('java-tools.tools.maven.treeview')
local util = require('java-tools.core.util')

local M = {}

---@param p java-tools.Project
---@return string|nil
local function build_file(p)
  for _, f in ipairs(p.build_files) do
    local base = vim.fs.basename(f)

    if base == 'pom.xml' or base == 'build.gradle' or base == 'build.gradle.kts' then
      return f
    end
  end
end

---@param p java-tools.Project
---@param list java-tools.Conflict[]|nil
---@param err string|nil
---@return java-tools.TreeNode[]
local function nodes(p, list, err)
  if not list then
    return { { label = 'Analysis failed: ' .. (err or ''):gsub('\n', ' '):sub(1, 200), hl = 'DiagnosticError' } }
  end

  local real = vim.tbl_filter(function(c)
    return c.kind ~= 'managed'
  end, list)
  local managed = vim.tbl_filter(function(c)
    return c.kind == 'managed'
  end, list)

  local function conflict_node(c)
    return {
      label = c.id,
      icon = c.kind == 'failed' and '' or '',
      hl = c.kind == 'failed' and 'DiagnosticError' or (c.kind == 'conflict' and 'DiagnosticWarn' or nil),
      detail = 'uses ' .. (c.selected or '?'),
      data = { conflict = c },
      children = vim.tbl_map(function(r)
        return {
          label = r.by .. ' → ' .. r.v,
          detail = r.direct and r.direct ~= r.by and ('via ' .. r.direct) or nil,
          data = { conflict = c, request = r },
          action = function()
            local file = build_file(p)

            if not file then
              return
            end

            local rows = conflicts.declared_rows(file, edit.lines(file))
            vim.cmd.wincmd('p')
            vim.cmd.edit(vim.fn.fnameescape(file))

            local row = rows[r.direct] or rows[c.id]

            if row then
              vim.api.nvim_win_set_cursor(0, { row + 1, 0 })
              vim.cmd('normal! zz')
            end
          end,
        }
      end, c.requests),
    }
  end

  local out = {
    {
      label = ('Conflicts (%d)'):format(#real),
      icon = '',
      expanded = true,
      children = #real > 0 and vim.tbl_map(conflict_node, real) or { { label = 'None', hl = 'DiagnosticOk' } },
    },
  }

  if #managed > 0 then
    table.insert(out, {
      label = ('Versions forced by the BOM (%d)'):format(#managed),
      icon = '',
      children = vim.tbl_map(conflict_node, managed),
    })
  end

  local compat = conflicts.compat(p)

  if #compat > 0 then
    table.insert(out, 1, {
      label = ('Compatibility (%d)'):format(#compat),
      icon = '',
      expanded = true,
      children = vim.tbl_map(function(f)
        return { label = f.message, hl = f.severity == 1 and 'DiagnosticError' or 'DiagnosticWarn' }
      end, compat),
    })
  end

  return out
end

function M.open()
  local p = require('java-tools.core.project').of()

  if p.build == 'none' then
    util.warn('Not a Maven or Gradle project')
    return
  end

  local view = treeview.open('conflicts:' .. p.root, {
    title = 'Dependency conflicts',
    width = 60,
    roots = { { label = 'Analyzing…', hl = 'Comment' } },
    header = function()
      return { ' Dependencies  ' .. vim.fs.basename(p.root), ' ? keys', '' }
    end,
    refresh = function(v)
      v.roots = { { label = 'Analyzing…', hl = 'Comment' } }
      treeview.render(v)
      conflicts.refresh(p, function(list, err)
        v.roots = nodes(p, list, err)
        treeview.render(v)
      end)
    end,
    keys = {
      {
        'p',
        'Pin one version for everyone',
        function(node, v)
          local c = node and node.data and node.data.conflict

          if not c then
            return
          end

          local versions = { c.selected }

          for _, r in ipairs(c.requests) do
            if not vim.list_contains(versions, r.v) then
              table.insert(versions, r.v)
            end
          end

          vim.ui.select(versions, { prompt = 'Pin ' .. c.id .. ' to' }, function(ver)
            local file = build_file(p)

            if ver and file then
              local g, a = c.id:match('^([^:]+):(.+)$')
              conflicts.commands['java-tools.deps.pin'] { file, g, a, ver }
              v.refresh(v)
            end
          end)
        end,
      },
      {
        'e',
        'Exclude it from the dependency that brings it (Maven)',
        function(node, v)
          local r = node and node.data and node.data.request
          local c = node and node.data and node.data.conflict
          local file = build_file(p)

          if not (r and c and file and vim.fs.basename(file) == 'pom.xml') then
            util.warn('Put the cursor on a request line of a Maven project')
            return
          end

          local dg, da = r.direct:match('^([^:]+):(.+)$')
          local g, a = c.id:match('^([^:]+):(.+)$')
          conflicts.commands['java-tools.deps.exclude'] { file, dg, da, g, a }
          v.refresh(v)
        end,
      },
      {
        'f',
        'Force the selected version (Gradle)',
        function(node, v)
          local c = node and node.data and node.data.conflict
          local file = build_file(p)

          if not (c and file and file:match('%.gradle')) then
            util.warn('Put the cursor on a conflict of a Gradle project')
            return
          end

          local g, a = c.id:match('^([^:]+):(.+)$')
          conflicts.commands['java-tools.deps.force'] { file, g, a, c.selected }
          v.refresh(v)
        end,
      },
      {
        'K',
        'Explain',
        function(node)
          local c = node and node.data and node.data.conflict

          if c then
            vim.lsp.util.open_floating_preview(
              vim.split(conflicts.explain(c), '\n'),
              'markdown',
              { border = 'rounded' }
            )
          end
        end,
      },
    },
  })

  view.refresh(view)
end

return M
