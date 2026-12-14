---@mod java-tools.java.index project index
---
---@brief [[
---What the Java sources of a project declare: entities, repositories, controllers and
---their request mappings, beans and @ConfigurationProperties classes.
---
---Nothing is read until a tool asks. The first build reads files in time slices of a
---few milliseconds and yields between them, so the editor never stalls. After that,
---saved files and edited buffers are rescanned one at a time.
---
---`get(root)` returns what is known right away, maybe still empty. `ready(root, fn)`
---calls `fn` once the first build is done. The `User JavaToolsIndex` autocmd fires
---with `data.root` after every change.
---@brief ]]

local scanner = require('java-tools.java.scanner')
local attribute = require('java-tools.java.index.attribute')
local compute_model = require('java-tools.java.index.model')
local store = require('java-tools.java.index.store')
local util = require('java-tools.core.util')

local indexes, scan_path, changed, build = store.indexes, store.scan_path, store.changed, store.build

local M = {}

-- How long the tree may go unread where there are no file system events.
local POLL_MS = 60000

M.physical = attribute.physical

---The index of a project, started on first use.
---@param root string
---@return java-tools.index.Index
function M.get(root)
  local idx = indexes[root]

  if not idx then
    idx = { root = root, files = {}, built = false, building = false, generation = 0, revision = 0, waiting = {} }
    indexes[root] = idx
    build(idx)
  end

  return idx
end

---Calls `fn` once the first build of `root` is done, right away when it is.
---@param root string
---@param fn fun(idx: java-tools.index.Index)
function M.ready(root, fn)
  local idx = M.get(root)

  if idx.built then
    fn(idx)
  else
    table.insert(idx.waiting, function()
      fn(idx)
    end)
  end
end

---Builds the index of `root` synchronously. For tests and commands that need it now.
---@param root string
---@param timeout? integer
---@return java-tools.index.Index
function M.wait(root, timeout)
  local idx = M.get(root)
  vim.wait(timeout or 10000, function()
    return idx.built
  end, 5)
  return idx
end

---Rescans one file, from its buffer when loaded.
---@param path string
function M.update(path)
  for root, idx in pairs(indexes) do
    if vim.startswith(path, root .. '/') and idx.built then
      local kind = scan_path(idx, path)

      if kind then
        changed(idx, kind)
      end
    end
  end
end

---Rescans every file whose mtime changed and picks up new or deleted ones.
function M.refresh_all()
  for _, idx in pairs(indexes) do
    if idx.built then
      build(idx)
    end
  end
end

local group = vim.api.nvim_create_augroup('java-tools.index', { clear = true })
local pending = {} ---@type table<integer, boolean>

vim.api.nvim_create_autocmd({ 'BufWritePost', 'BufDelete' }, {
  group = group,
  pattern = '*.java',
  callback = function(args)
    M.update(vim.fs.normalize(vim.api.nvim_buf_get_name(args.buf)))
  end,
})

vim.api.nvim_create_autocmd({ 'TextChanged', 'InsertLeave' }, {
  group = group,
  pattern = '*.java',
  callback = function(args)
    local buf = args.buf

    if pending[buf] then
      return
    end

    pending[buf] = true
    vim.defer_fn(function()
      pending[buf] = nil

      if vim.api.nvim_buf_is_valid(buf) then
        M.update(vim.fs.normalize(vim.api.nvim_buf_get_name(buf)))
      end
    end, 500)
  end,
})

vim.api.nvim_create_autocmd({ 'FocusGained', 'ShellCmdPost' }, {
  group = group,
  callback = function()
    M.refresh_all()
  end,
})

---The derived model of a project, recomputed only after a change.
---@param root string
---@return java-tools.index.Model
function M.model(root)
  local idx = M.get(root)

  -- Files added or deleted outside Neovim are picked up when Neovim gains focus, a shell
  -- command ends or the file system says so. Only where it can't say so is the tree read
  -- again now and then, and that is slow and in slices.
  local now = vim.uv.now()

  if idx.built and not idx.building and #(idx.watchers or {}) == 0 and now - (idx.checked or 0) > POLL_MS then
    idx.checked = now
    build(idx)
  end

  if not idx.model or idx.model_gen ~= idx.generation then
    idx.model = compute_model.compute(idx)
    idx.model_gen = idx.generation
  end

  return idx.model
end

---The model of the project of a buffer.
---@param buf? integer
---@return java-tools.index.Model, string root
function M.model_of(buf)
  local root = require('java-tools.core.project').root_of(buf or 0)

  return M.model(root), root
end

---Whether the first build of a project is done.
---@param root string
---@return boolean
function M.is_built(root)
  local idx = indexes[root]
  return idx ~= nil and idx.built
end

---The scanned file at `path`, scanning the buffer if it changed.
---@param path string
---@return java-tools.java.File|nil
function M.file(path)
  for root, idx in pairs(indexes) do
    if vim.startswith(path, root .. '/') then
      local kind = idx.built and scan_path(idx, path)

      if kind then
        changed(idx, kind)
      end

      local e = idx.files[path]
      return e and e.file
    end
  end

  local text = util.file_text(path)
  return text and scanner.scan(text)
end

---Drops every index. For tests.
function M.reset()
  store.reset()
end

return M
