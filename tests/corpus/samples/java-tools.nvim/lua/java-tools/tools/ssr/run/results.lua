---@mod java-tools.tools.ssr.run.results the results panel and quickfix list

local state = require('java-tools.tools.ssr.run.state')
local util = require('java-tools.core.util')

local M = {}

local QF_TYPE = { error = 'E', warning = 'W', info = 'I', hint = 'N' }
local HL = { error = 'DiagnosticError', warning = 'DiagnosticWarn', info = 'DiagnosticInfo', hint = 'DiagnosticHint' }

function M.relpath(root, path)
  if vim.startswith(path, root .. '/') then
    return path:sub(#root + 2)
  end

  return path
end

---Fills the quickfix list with the last results.
function M.to_quickfix()
  local last = state.last

  if not last then
    return
  end

  local items = {}

  for _, r in ipairs(last.results) do
    if not r.excluded then
      items[#items + 1] = {
        filename = r.path,
        lnum = r.row + 1,
        type = QF_TYPE[r.severity],
        col = r.col + 1,
        text = vim.split(r.text, '\n', { plain = true })[1]
          .. (r.replacement and ('  =>  ' .. r.replacement:gsub('\n', ' ')) or ''),
      }
    end
  end

  vim.fn.setqflist({}, ' ', { title = 'SSR: ' .. last.job.name, items = items })
end

---Opens the results panel of the last search.
function M.panel()
  local last = state.last

  if not last then
    util.notify('No structural search yet')
    return
  end

  local panel = require('java-tools.java.panel')
  local root = last.job.root

  panel.open {
    name = 'java-tools://ssr',
    title = ('%s: %d in %d files, %.0f ms'):format(last.job.name, #last.results, last.count, last.ms),
    width = 70,
    build = function()
      local by_file, order = {}, {}

      for _, r in ipairs(last.results) do
        if not by_file[r.path] then
          by_file[r.path] = {}
          order[#order + 1] = r.path
        end

        table.insert(by_file[r.path], r)
      end

      local nodes = {}

      for _, path in ipairs(order) do
        local children = {}

        for _, r in ipairs(by_file[path]) do
          local line = vim.trim(vim.split(r.text, '\n', { plain = true })[1])

          children[#children + 1] = {
            text = (r.excluded and '- ' or '') .. (r.row + 1) .. ': ' .. line,
            hl = r.excluded and 'Comment' or HL[r.severity],
            detail = (r.severity and ('[' .. r.severity .. '] ') or '')
              .. (r.unchecked and '(type not checked) ' or '')
              .. (r.replacement and ('=> ' .. vim.split(r.replacement, '\n', { plain = true })[1]) or ''),
            data = r,
            action = function()
              vim.cmd('wincmd p')
              util.jump(r.path, r.row, r.col)
            end,
          }
        end

        nodes[#nodes + 1] = {
          text = M.relpath(root, path),
          detail = tostring(#children),
          open = true,
          children = children,
        }
      end

      if #nodes == 0 then
        nodes[1] = { text = 'No matches' }
      end

      return nodes
    end,
    keys = {
      {
        'x',
        'Leave this match out of the replace, or bring it back',
        function(node)
          if node and node.data then
            node.data.excluded = not node.data.excluded
            vim.b.java_tools_refresh()
          end
        end,
      },
      {
        'r',
        'Replace every match that is not left out, with a preview first',
        function()
          require('java-tools.tools.ssr.run.replace').preview()
        end,
      },
      {
        'Q',
        'Send the matches to the quickfix list',
        function()
          M.to_quickfix()
          vim.cmd('copen')
        end,
      },
    },
  }
end

return M
