---@mod java-tools.archive safe unpacking
---
---@brief [[
---Unpacks a .zip, .vsix or .tar.gz into a fresh temporary folder, never straight into the
---destination. Before anything is written the listing is checked, and an archive with an
---absolute path, a `..` segment or a link is refused, so a bad archive can't write
---outside the folder it was given. The caller then moves the folder it expects into place.
---@brief ]]

local M = {}

---@class java-tools.archive.Entry
---@field name string
---@field kind string `l` or `h` for a link, anything else for the rest.

---Why an archive can't be unpacked safely, or nil when its entries are fine.
---@param entries java-tools.archive.Entry[]
---@return string|nil reason
function M.unsafe(entries)
  for _, e in ipairs(entries) do
    if e.name:sub(1, 1) == '/' or e.name:sub(1, 1) == '\\' or e.name:match('^%a:') then
      return 'it has an absolute path: ' .. e.name
    end

    for segment in e.name:gmatch('[^/\\]+') do
      if segment == '..' then
        return 'it has a path that leaves the folder: ' .. e.name
      end
    end

    if e.kind == 'l' or e.kind == 'h' then
      return 'it has a link: ' .. e.name
    end
  end
end

---Entries of an `unzip -Z` listing.
---@param out string
---@return java-tools.archive.Entry[]
function M.parse_zip(out)
  local entries = {}

  for line in out:gmatch('[^\r\n]+') do
    -- perms, version, os, size, text/binary, method, date, time, name
    local kind, name = line:match('^([-dlcbps])[-rwxsStT?]+%s+%S+%s+%S+%s+%d+%s+%S+%s+%S+%s+%S+%s+%S+%s+(.+)$')

    if kind then
      table.insert(entries, { name = name, kind = kind })
    end
  end

  return entries
end

---The entries of an `unzip -Z` listing, or nil and why when it can't be trusted. A line the parser
---does not understand is dropped without a word, and an entry that is not checked is a way past
---the checks, so the listing has to account for every file its summary line counts.
---@param out string
---@return java-tools.archive.Entry[]|nil entries, string|nil err
function M.zip_entries(out)
  local entries = M.parse_zip(out)

  if tonumber(out:match('\n(%d+) files?, ')) ~= #entries then
    return nil, 'its listing could not be checked entry by entry'
  end

  return entries
end

---Entries of a tar listing, from its names and its verbose lines in the same order.
---@param names string
---@param verbose string
---@return java-tools.archive.Entry[]
function M.parse_tar(names, verbose)
  local kinds = {}

  for line in verbose:gmatch('[^\r\n]+') do
    table.insert(kinds, line:sub(1, 1))
  end

  local entries = {}

  for line in names:gmatch('[^\r\n]+') do
    table.insert(entries, { name = line, kind = kinds[#entries + 1] or '-' })
  end

  return entries
end

---@param cmd string[]
---@param cb fun(out: string|nil, err: string|nil)
local function run(cmd, cb)
  require('java-tools.core.children').track(vim.system(cmd, { text = true }, function(res)
    vim.schedule(function()
      if res.code ~= 0 then
        cb(nil, vim.trim(res.stderr or ''))
      else
        cb(res.stdout or '')
      end
    end)
  end))
end

---@param archive string
---@param cb fun(entries: java-tools.archive.Entry[]|nil, err: string|nil)
local function list(archive, cb)
  if archive:match('%.tar%.gz$') then
    return run({ 'tar', '-tzf', archive }, function(names, err)
      if not names then
        return cb(nil, err)
      end

      run({ 'tar', '-tzvf', archive }, function(verbose, err2)
        cb(verbose and M.parse_tar(names, verbose), err2)
      end)
    end)
  end

  run({ 'unzip', '-Z', archive }, function(out, err)
    if not out then
      return cb(nil, err)
    end

    cb(M.zip_entries(out))
  end)
end

---Unpacks an archive into a new empty folder after checking its listing.
---The caller owns the folder and deletes it.
---@param archive string .zip, .vsix or .tar.gz
---@param members? string[] Only these zip members, like `{ 'extension/*' }`.
---@param cb fun(dir: string|nil, err: string|nil)
function M.extract(archive, members, cb)
  list(archive, function(entries, err)
    if not entries then
      return cb(nil, 'could not read ' .. vim.fs.basename(archive) .. ': ' .. tostring(err))
    end

    local reason = M.unsafe(entries)

    if reason then
      return cb(nil, vim.fs.basename(archive) .. ' was refused, ' .. reason)
    end

    local dir = vim.fn.tempname()
    vim.fn.mkdir(dir, 'p', tonumber('700', 8))

    local cmd = { 'unzip', '-q', archive }

    if archive:match('%.tar%.gz$') then
      cmd = { 'tar', '--no-same-owner', '-xzf', archive, '-C', dir }
    else
      vim.list_extend(cmd, members or {})
      vim.list_extend(cmd, { '-d', dir })
    end

    run(cmd, function(_, uerr)
      if uerr then
        vim.fn.delete(dir, 'rf')
        return cb(nil, 'could not unpack ' .. vim.fs.basename(archive) .. ': ' .. uerr)
      end

      cb(dir)
    end)
  end)
end

---The name of the one folder an unpacked archive holds, or nil when it holds anything else.
---@param dir string
---@return string|nil
function M.single_folder(dir)
  local found = {}

  for name, kind in vim.fs.dir(dir) do
    table.insert(found, { name = name, kind = kind })
  end

  if #found == 1 and found[1].kind == 'directory' then
    return found[1].name
  end
end

---Moves a folder to a path that does not exist yet, across file systems too.
---@param from string
---@param to string
---@return string|nil err
function M.move(from, to)
  vim.fn.mkdir(vim.fs.dirname(to), 'p')

  if vim.uv.fs_rename(from, to) then
    return nil
  end

  local res = vim.system({ 'mv', '--', from, to }, { text = true }):wait()

  return res.code ~= 0 and vim.trim(res.stderr or 'mv failed') or nil
end

return M
