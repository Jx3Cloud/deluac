---@mod java-tools.tools.liquibase.actions.panel the changelogs panel

local report_mod = require('java-tools.tools.liquibase.actions.report')
local util = require('java-tools.core.util')

local M = {}

local STATE_HL = {
  applied = 'DiagnosticOk',
  pending = 'DiagnosticWarn',
  failed = 'DiagnosticError',
  mismatch = 'DiagnosticError',
}

local function change_label(ch)
  local a = ch.attrs
  local target = a.tableName or a.baseTableName or a.oldTableName or a.sequenceName or a.indexName or ''

  if ch.type == 'addColumn' or ch.type == 'createTable' then
    local cols = {}

    for _, c in ipairs(ch.columns) do
      cols[#cols + 1] = tostring(c.attrs.name)
    end

    if ch.type == 'addColumn' then
      return ('addColumn %s.%s'):format(target, table.concat(cols, ', '))
    end
  end

  if a.columnName then
    return ('%s %s.%s'):format(ch.type, target, a.columnName)
  end

  return vim.trim(ch.type .. ' ' .. tostring(target))
end

---Panel of change sets, by file, with their changes.
---@param root string
function M.open(root)
  require('java-tools.java.panel').open {
    name = 'java-tools://changelogs',
    title = 'Liquibase changelogs',
    position = 'right',
    build = function()
      local _, log = require('java-tools.tools.liquibase.replay').get(root)
      local nodes = {}
      local by_file = {}
      local report = require('java-tools.tools.liquibase.actions.goals').state[root]

      for _, f in ipairs(log.files) do
        by_file[f] = {
          text = vim.fn.fnamemodify(f, ':t'),
          hl = f == log.master and 'Title' or 'Directory',
          children = {},
          data = { path = f },
          open = true,
        }
        nodes[#nodes + 1] = by_file[f]
      end

      for _, cs in ipairs(log.changesets) do
        local children = {}

        for _, ch in ipairs(cs.changes) do
          children[#children + 1] = {
            text = change_label(ch),
            hl = 'Identifier',
            data = { path = cs.file },
            action = function()
              vim.cmd('wincmd p')
              util.jump(cs.file, ch.row, 0)
            end,
          }
        end

        local state, detail = nil, nil

        if report then
          state, detail = report_mod.state_of(report, cs.id, cs.author)
        end

        local node = {
          text = cs.id,
          detail = cs.author .. (detail and ('  ' .. detail) or ''),
          hl = STATE_HL[state] or 'Number',
          children = children,
          data = { path = cs.file },
          action = #children == 0 and function()
            vim.cmd('wincmd p')
            util.jump(cs.file, cs.row, 0)
          end or nil,
        }

        table.insert(by_file[cs.file].children, node)
      end

      for _, e in ipairs(log.errors) do
        nodes[#nodes + 1] = {
          text = '! ' .. e.message,
          hl = 'DiagnosticError',
          detail = vim.fn.fnamemodify(e.file, ':t'),
          action = function()
            vim.cmd('wincmd p')
            util.jump(e.file, e.row, 0)
          end,
        }
      end

      if #nodes == 0 then
        nodes[1] = { text = 'No master changelog. Press a to create one.', hl = 'Comment' }
      end

      return nodes
    end,
    keys = {
      {
        'e',
        'open the changelog file',
        function(node)
          if node and node.data and node.data.path then
            vim.cmd('wincmd p')
            util.jump(node.data.path, 0, 0)
          end
        end,
      },
      {
        'a',
        'add a new changelog',
        function()
          vim.cmd('wincmd p')
          require('java-tools.tools.liquibase.actions').new(root)
        end,
      },
      {
        'g',
        'generate a change set from the entities',
        function()
          vim.cmd('wincmd p')
          require('java-tools.tools.liquibase.actions').generate(root)
        end,
      },
      {
        's',
        'liquibase status: what the database has applied',
        function()
          local goals = require('java-tools.tools.liquibase.actions.goals')

          goals.refresh(root, function(r)
            local _, log = require('java-tools.tools.liquibase.replay').get(root)
            util.notify(report_mod.summary(r, log.changesets))
          end)
        end,
      },
      {
        'b',
        'roll back the last change sets (asks how many)',
        function()
          vim.cmd('wincmd p')
          require('java-tools.tools.liquibase.actions.goals').rollback(root)
        end,
      },
      {
        'u',
        'liquibase update',
        function()
          vim.cmd('wincmd p')
          require('java-tools.tools.liquibase.actions').run(root, 'update')
        end,
      },
    },
  }
end

return M
