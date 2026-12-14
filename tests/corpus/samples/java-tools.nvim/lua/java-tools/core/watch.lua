---@mod java-tools.core.watch when files may have changed
---
---@brief [[
---Some answers are built from files that rarely change, like the schema a project's
---migrations add up to. Asking the file system on every request whether they changed costs
---milliseconds with a few hundred files, and a request comes with every Java file that is
---checked.
---
---Instead, whoever builds such an answer calls `mark` with the files it read, and `valid`
---says the answer is still good until something could have changed them: a save, an edit or
---a new file of a kind they read, Neovim gaining focus, or a shell command finishing. Then the owner
---checks its stamps once and marks the answer again.
---@brief ]]

local M = {}

local valid = {} ---@type table<string, boolean>
local watched = {} ---@type table<string, boolean>

---@param root string
---@param key string
---@return string
local function id(root, key)
  return root .. '\0' .. key
end

---Whether nothing that `mark` was given has changed since.
---@param root string
---@param key string Names the answer, so one project can hold several.
---@return boolean
function M.valid(root, key)
  return valid[id(root, key)] == true
end

---Says the answer for `root` and `key` was just checked against the file system.
---@param root string
---@param key string
---@param files string[] The files it was built from, whose edits make it stale.
function M.mark(root, key, files)
  valid[id(root, key)] = true

  for _, f in ipairs(files) do
    watched[f] = true
  end
end

local kept = {} ---@type table<string, { value: any }>

---Keeps what `build` makes until something could have changed the files it read.
---@generic T
---@param root string
---@param key string Names the answer, so one project can hold several.
---@param build fun(): T, string[] The answer, and the files it was built from.
---@return T
function M.memo(root, key, build)
  local hit = kept[id(root, key)]

  if hit and M.valid(root, key) then
    return hit.value
  end

  local value, files = build()
  kept[id(root, key)] = { value = value }
  M.mark(root, key, files)

  return value
end

---Makes every answer check the file system again on its next use.
function M.invalidate()
  valid = {}
end

local group = vim.api.nvim_create_augroup('java-tools.watch', { clear = true })

vim.api.nvim_create_autocmd({ 'FocusGained', 'ShellCmdPost' }, { group = group, callback = M.invalidate })

local PATTERNS = { '*.sql', '*.xml', '*.yaml', '*.yml', '*.json', '*.properties', '*.html' }

-- A file that was saved, deleted or opened may be a new one, so these always count.
vim.api.nvim_create_autocmd({ 'BufWritePost', 'BufDelete', 'BufReadPost', 'BufNewFile' }, {
  group = group,
  pattern = PATTERNS,
  callback = M.invalidate,
})

-- Edits count before they are saved, since completion reads open buffers too. Only the
-- files an answer was built from matter here.
vim.api.nvim_create_autocmd({ 'TextChanged', 'InsertLeave' }, {
  group = group,
  pattern = PATTERNS,
  callback = function(args)
    if watched[vim.fs.normalize(args.file)] then
      M.invalidate()
    end
  end,
})

return M
