---@mod java-tools.util.files files and folders
---
---@brief [[
---Checks, reads, writes and searches files and folders without a shell ever seeing a path.
---@brief ]]

local M = {}

---@param path string
---@return boolean
function M.exists(path)
  return vim.uv.fs_stat(path) ~= nil
end

---Paths under `dir` matching a glob like `*.xml`, `db/migration/*` or `**/*.java`.
---Unlike vim.fn.glob, no shell ever sees the path, so a backtick in a name taken from a
---project can't run a command.
---@param dir string
---@param pattern string
---@return string[] sorted
function M.glob(dir, pattern)
  local out = {}

  if not M.is_dir(dir) then
    return out
  end

  local match = vim.glob.to_lpeg(pattern)
  local depth = pattern:find('**', 1, true) and 40 or (select(2, pattern:gsub('/', '')) + 1)

  for name in vim.fs.dir(dir, { depth = depth }) do
    if match:match(name) then
      table.insert(out, vim.fs.joinpath(dir, name))
    end
  end

  table.sort(out)

  return out
end

---@param path string
---@return boolean
function M.is_dir(path)
  local stat = vim.uv.fs_stat(path)
  return stat ~= nil and stat.type == 'directory'
end

---@param path string
---@return string|nil
function M.read_file(path)
  local fd = io.open(path, 'rb')

  if not fd then
    return nil
  end

  local data = fd:read('*a')
  fd:close()

  return data
end

---Writes a file, creating its folder. With `private`, the file is readable by its owner only
---and new folders are too, for passwords, environment values and anything else secret.
---@param path string
---@param data string
---@param opts? { private?: boolean, append?: boolean }
---@return boolean ok
function M.write_file(path, data, opts)
  opts = opts or {}
  local private = opts.private

  vim.fn.mkdir(vim.fs.dirname(path), 'p', private and tonumber('700', 8) or tonumber('755', 8))

  local fd = vim.uv.fs_open(path, opts.append and 'a' or 'w', private and tonumber('600', 8) or tonumber('644', 8))

  if not fd then
    return false
  end

  -- The mode above only applies to a new file. Tighten one that already exists.
  if private then
    vim.uv.fs_fchmod(fd, tonumber('600', 8))
  end

  local written = vim.uv.fs_write(fd, data, opts.append and -1 or 0)
  vim.uv.fs_close(fd)

  return written == #data
end

---@param path string
---@return number|nil
function M.mtime(path)
  local stat = vim.uv.fs_stat(path)
  return stat and stat.mtime.sec + stat.mtime.nsec / 1e9
end

---Text of a file, from its buffer when one is loaded so unsaved edits count.
---@param path string
---@return string|nil
function M.file_text(path)
  local buf = vim.fn.bufnr(path)

  if buf ~= -1 and vim.api.nvim_buf_is_loaded(buf) then
    return table.concat(vim.api.nvim_buf_get_lines(buf, 0, -1, false), '\n')
  end

  return M.read_file(path)
end

---Every file under `dir` whose name matches the Lua pattern, skipping build output and VCS folders.
---@param dir string
---@param pattern string
---@param skip? table<string, boolean>
---@return string[]
function M.find_files(dir, pattern, skip)
  skip = skip or { ['.git'] = true, target = true, build = true, node_modules = true, ['.gradle'] = true, out = true }
  local found = {}

  for name, kind in
    vim.fs.dir(dir, {
      depth = 30,
      skip = function(d)
        return not skip[vim.fs.basename(d)]
      end,
    })
  do
    if kind == 'file' and vim.fs.basename(name):match(pattern) then
      table.insert(found, vim.fs.joinpath(dir, name))
    end
  end

  table.sort(found)

  return found
end

return M
