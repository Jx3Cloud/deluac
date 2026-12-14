---@mod java-tools.progress progress messages
---
---@brief [[
---Long work (downloads, builds, project generation) shows its progress in fidget.nvim
---when it's installed. Without it, one line in the message area replaces itself, so
---updates never pile up into a "Press ENTER" prompt. Only the final line is kept in
---|:messages|.
---@brief ]]

local M = {}

---@class java-tools.progress.Token
---@field handle? table fidget's progress handle
---@field title string

local function fidget()
  local ok, progress = pcall(require, 'fidget.progress')
  return ok and progress.handle and progress or nil
end

---Shows one line in the message area, replacing whatever is there.
---@param text string
---@param keep boolean Keep it in :messages.
local function echo(text, keep)
  vim.schedule(function()
    local width = vim.o.columns - 12
    text = text:gsub('\n', ' ')

    if vim.fn.strdisplaywidth(text) > width then
      text = vim.fn.strcharpart(text, 0, width) .. '…'
    end

    vim.cmd.redraw()
    vim.api.nvim_echo({ { 'Java: ', 'Title' }, { text } }, keep, {})
  end)
end

---@param title string
---@return java-tools.progress.Token
function M.begin(title)
  local f = fidget()

  if f then
    local ok, handle = pcall(f.handle.create, {
      title = title,
      message = '',
      lsp_client = { name = 'java-tools' },
      percentage = 0,
    })

    if ok then
      return { handle = handle, title = title }
    end
  end

  echo(title, false)

  return { title = title }
end

---@param token java-tools.progress.Token|nil
---@param msg string
---@param percent? integer
function M.report(token, msg, percent)
  if not token then
    return
  end

  if token.handle then
    pcall(token.handle.report, token.handle, { message = msg, percentage = percent })
    return
  end

  echo(msg .. (percent and (' ' .. percent .. '%') or ''), false)
end

---@param token java-tools.progress.Token|nil
---@param msg string
---@param failed? boolean
function M.finish(token, msg, failed)
  if not token then
    return
  end

  if token.handle then
    pcall(token.handle.report, token.handle, { message = msg, percentage = 100 })
    pcall(token.handle.finish, token.handle)

    if failed then
      require('java-tools.core.util').error(msg)
    end

    return
  end

  if failed then
    require('java-tools.core.util').error(msg)
  else
    echo(msg, true)
  end
end

return M
