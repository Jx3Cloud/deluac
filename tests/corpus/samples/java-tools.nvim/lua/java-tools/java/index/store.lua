---@mod java-tools.java.index.store Index store and builder
---
---@brief [[
---Holds the per project file indexes and fills them: scans one file from disk or from
---its loaded buffer, and builds a whole index in time slices.
---@brief ]]

local events = require('java-tools.java.index.events')
local scanner = require('java-tools.java.scanner')
local shape = require('java-tools.java.index.shape')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.index.FileEntry
---@field path string
---@field stamp any mtime or buffer changedtick
---@field file java-tools.java.File

---@class java-tools.index.Index
---@field root string
---@field files table<string, java-tools.index.FileEntry>
---@field built boolean
---@field building boolean
---@field generation integer Counts changes to what the files declare.
---@field revision integer Counts every change, edits inside method bodies included.
---@field waiting fun()[]
---@field watchers? uv.uv_fs_event_t[] File system watches on the source directories, when the platform has them.
---@field refresh_timer? uv.uv_timer_t
---@field checked? integer When the tree was last read, in vim.uv.now() milliseconds.
---@field model? java-tools.index.Model
---@field model_gen? integer

local indexes = {} ---@type table<string, java-tools.index.Index>
M.indexes = indexes

local SLICE_MS = 8

-- Events come in bursts, like a branch switch, and one rebuild covers them.
local REFRESH_DELAY = 300

---@param root string
---@return string[]
local function source_dirs(root)
  local project = require('java-tools.core.project')
  local dirs = project.source_dirs(root, 'main')
  vim.list_extend(dirs, project.source_dirs(root, 'test'))

  if #dirs == 0 and util.is_dir(vim.fs.joinpath(root, 'src')) then
    dirs = { vim.fs.joinpath(root, 'src') }
  end

  return dirs
end

---What a scan found: nothing new, only moved positions, or different declarations.
---@alias java-tools.index.Change 'moved'|'declared'

---Records a change. Edits that only move positions leave the generation alone, so the
---model and everything built from it stay valid, and nobody is told to re-check.
---@param idx java-tools.index.Index
---@param kind? java-tools.index.Change
local function changed(idx, kind)
  idx.revision = idx.revision + 1

  if kind == 'moved' then
    return
  end

  idx.generation = idx.generation + 1
  idx.model = nil

  vim.schedule(function()
    vim.api.nvim_exec_autocmds('User', { pattern = 'JavaToolsIndex', data = { root = idx.root }, modeline = false })
  end)
end

---The loaded buffer of a file, if there is one.
---@param path string
---@return integer|nil
local function loaded_buf(path)
  local buf = vim.fn.bufnr(path)

  return buf ~= -1 and vim.api.nvim_buf_is_loaded(buf) and buf or nil
end

---Reads and scans a file, from its buffer when loaded so unsaved edits count. The scan
---of a buffer is the one the language server providers share.
---@param path string
---@param buf integer|nil
---@return java-tools.java.File|nil
local function read(path, buf)
  if buf then
    local ok, file = pcall(function()
      return require('java-tools.java.analysis').of(buf).scan
    end)

    return ok and file or nil
  end

  local text = util.read_file(path)
  local ok, file = pcall(scanner.scan, text or '')

  return text and ok and file or nil
end

---Scans one file from disk or from its loaded buffer.
---@param idx java-tools.index.Index
---@param path string
---@param loaded? integer|false The loaded buffer of the file, when the caller knows it.
---@return java-tools.index.Change|nil
local function scan_path(idx, path, loaded)
  local buf = loaded

  if buf == nil then
    buf = loaded_buf(path)
  end

  buf = buf or nil
  local old = idx.files[path]

  -- A buffer is checked by its changedtick and a file by its mtime, before reading it.
  local stamp = buf and 'b' .. vim.api.nvim_buf_get_changedtick(buf) or util.mtime(path)

  if not stamp then
    idx.files[path] = nil

    return old and 'declared' or nil
  end

  if old and old.stamp == stamp then
    return nil
  end

  local file = read(path, buf)

  if not file then
    return nil
  end

  if old and shape.same(old.file, file) then
    shape.move(old.file, file)
    old.stamp = stamp

    return 'moved'
  end

  idx.files[path] = { path = path, stamp = stamp, file = file }

  return 'declared'
end

---Every loaded buffer by its file name.
---@return table<string, integer>
local function loaded_buffers()
  local open = {}

  for _, buf in ipairs(vim.api.nvim_list_bufs()) do
    if vim.api.nvim_buf_is_loaded(buf) then
      open[vim.fs.normalize(vim.api.nvim_buf_get_name(buf))] = buf
    end
  end

  return open
end

---The Java files under the source directories, one per call, nil at the end. The walk
---is lazy, so a big tree is read a few entries at a time.
---@param dirs string[]
---@return fun(): string|nil
local function walker(dirs)
  local d, entries = 0, nil

  return function()
    while true do
      if not entries then
        d = d + 1

        if not dirs[d] then
          return nil
        end

        entries = vim.fs.dir(dirs[d], { depth = 40 })
      end

      local name, kind = entries()

      if not name then
        entries = nil
      elseif kind == 'file' and name:match('%.java$') then
        return vim.fs.joinpath(dirs[d], name)
      end
    end
  end
end

---Builds the index in time slices. Walking the tree, reading the files' mtimes and
---scanning what changed all share the slices, so none of it holds the editor up.
---@param idx java-tools.index.Index
local function build(idx)
  if idx.building then
    return
  end

  idx.building = true
  local t_start = vim.uv.hrtime()
  local next_path = walker(source_dirs(idx.root))
  local seen, count = {}, 0
  local any ---@type java-tools.index.Change|nil

  local function step()
    local t0 = vim.uv.hrtime()
    local open = loaded_buffers()

    for path in next_path do
      seen[path] = true
      count = count + 1

      local kind = scan_path(idx, path, open[path] or false)

      if kind and any ~= 'declared' then
        any = kind
      end

      if (vim.uv.hrtime() - t0) / 1e6 > SLICE_MS then
        vim.schedule(step)
        return
      end
    end

    for p in pairs(idx.files) do
      if not seen[p] then
        idx.files[p] = nil
        any = 'declared'
      end
    end

    idx.building = false
    idx.built = true
    idx.checked = vim.uv.now()
    idx.build_ms = (vim.uv.hrtime() - t_start) / 1e6
    idx.file_count = count

    if any then
      changed(idx, any)
    end

    M.watch(idx)

    local waiting = idx.waiting
    idx.waiting = {}

    for _, fn in ipairs(waiting) do
      pcall(fn)
    end
  end

  step()
end

---Rebuilds the index once the file system has been quiet for a moment.
---@param idx java-tools.index.Index
local function refresh_soon(idx)
  idx.refresh_timer = idx.refresh_timer or vim.uv.new_timer()
  idx.refresh_timer:start(REFRESH_DELAY, 0, function()
    vim.schedule(function()
      if indexes[idx.root] == idx then
        build(idx)
      end
    end)
  end)
end

---Has the index follow file system events, where they can be had.
---@param idx java-tools.index.Index
function M.watch(idx)
  if not idx.watchers then
    idx.watchers = events.watch(source_dirs(idx.root), function()
      refresh_soon(idx)
    end)
  end
end

M.changed = changed
M.scan_path = scan_path
M.build = build

---Drops every index. For tests.
function M.reset()
  for root, idx in pairs(indexes) do
    events.stop(idx.watchers or {})

    if idx.refresh_timer then
      idx.refresh_timer:stop()
      idx.refresh_timer:close()
    end

    indexes[root] = nil
  end
end

return M
