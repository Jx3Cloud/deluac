---@mod java-tools.tools.database.redis_ui.console Redis console
---
---@brief [[
---A scratch buffer where a line is run as a Redis command and the reply is printed
---below it, like redis-cli.
---@brief ]]

local redis = require('java-tools.tools.database.redis')
local resp = require('java-tools.tools.database.resp')
local util = require('java-tools.core.util')

local M = {}

---Runs the command on the cursor line of a console and writes the reply below it.
---@param buf integer
---@param src java-tools.db.Source
function M.run_line(buf, src)
  local row = vim.api.nvim_win_get_cursor(0)[1]
  local line = vim.api.nvim_buf_get_lines(buf, row - 1, row, false)[1] or ''
  line = vim.trim(line:gsub('^>%s*', ''))

  if line == '' or line:match('^#') then
    return
  end

  local args = resp.split_command(line)
  local t0 = vim.uv.hrtime()

  redis.call(src, args, function(reply)
    if not vim.api.nvim_buf_is_valid(buf) then
      return
    end

    local out = resp.format(reply, '  ')
    table.insert(out, ('  # %.1f ms'):format((vim.uv.hrtime() - t0) / 1e6))
    table.insert(out, '')
    vim.api.nvim_buf_set_lines(buf, row, row, false, out)

    -- Leave the cursor on a fresh line for the next command.
    local after = row + #out

    if after >= vim.api.nvim_buf_line_count(buf) then
      vim.api.nvim_buf_set_lines(buf, after, after, false, { '' })
    end

    for _, win in ipairs(util.wins_of(buf)) do
      pcall(vim.api.nvim_win_set_cursor, win, { after + 1, 0 })
    end
  end)
end

---Opens the command console of a Redis source.
---@param root string
---@param src java-tools.db.Source
function M.console(root, src)
  local _ = root
  vim.cmd('botright new')
  local buf = vim.api.nvim_get_current_buf()
  vim.bo[buf].buftype = 'nofile'
  vim.bo[buf].bufhidden = 'hide'
  vim.bo[buf].swapfile = false
  pcall(vim.api.nvim_buf_set_name, buf, 'java-tools://redis-console/' .. src.id)
  vim.api.nvim_buf_set_lines(buf, 0, -1, false, {
    '# ' .. src.name .. ' · type a command, <CR> runs the line',
    '',
  })
  vim.api.nvim_win_set_cursor(0, { 2, 0 })

  vim.keymap.set('n', '<CR>', function()
    M.run_line(buf, src)
  end, { buffer = buf, desc = 'Run the Redis command on this line' })
  vim.keymap.set('i', '<CR>', function()
    vim.cmd.stopinsert()
    vim.schedule(function()
      M.run_line(buf, src)
    end)
  end, { buffer = buf, desc = 'Run the Redis command on this line' })
end

return M
