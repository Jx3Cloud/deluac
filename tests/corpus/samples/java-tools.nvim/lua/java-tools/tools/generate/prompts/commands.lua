---@mod java-tools.tools.generate.prompts.commands client commands of jdtls
---
---@brief [[
---Answers the commands jdtls asks the client to run: choosing between imports with the
---same name, listing references and implementations, and applying a workspace edit.
---@brief ]]

local support = require('java-tools.tools.generate.prompts.support')
local util = require('java-tools.core.util')

local M = {}

---`java.action.organizeImports.chooseImports`: jdtls asks which type an ambiguous name means.
---It waits for the answer, so this returns the picks synchronously through a coroutine-free picker.
---@param args any[]
---@return table[]
function M.choose_imports(args)
  local uri, selections = args[1], args[2] or {}
  local choices = {}
  local buf = vim.uri_to_bufnr(uri)
  local ns = vim.api.nvim_create_namespace('java-tools.imports')

  for _, sel in ipairs(selections) do
    local candidates = sel.candidates or {}
    local choice = candidates[1]

    if #candidates > 1 then
      local r = sel.range

      if r and vim.api.nvim_buf_is_loaded(buf) then
        pcall(vim.api.nvim_buf_set_extmark, buf, ns, r.start.line, r.start.character, {
          end_row = r['end'].line,
          end_col = r['end'].character,
          hl_group = 'IncSearch',
        })
        vim.cmd.redraw()
      end

      local items = vim.tbl_map(function(c)
        return c.fullyQualifiedName
      end, candidates)
      local idx = vim.fn.inputlist(vim.list_extend(
        { 'Import which one?' },
        vim.tbl_map(function(i)
          return i .. '. ' .. items[i]
        end, vim.fn.range(1, #items))
      ))
      vim.api.nvim_buf_clear_namespace(buf, ns, 0, -1)
      choice = candidates[idx] or candidates[1]
    end

    table.insert(choices, choice)
  end

  return choices
end

---`java.show.references` and `java.show.implementations`: put locations in the quickfix list.
---@param title string
function M.show_locations(title)
  return function(cmd)
    local args = cmd.arguments or cmd
    local locations = args[3] or {}

    if #locations == 0 then
      util.notify('No ' .. title:lower())
      return
    end

    vim.fn.setqflist({}, ' ', { title = title, items = vim.lsp.util.locations_to_items(locations, 'utf-16') })
    vim.cmd('botright copen')
  end
end

function M.apply_workspace_edit(cmd)
  for _, edit in ipairs(cmd.arguments or {}) do
    support.apply(edit)
  end
end

return M
