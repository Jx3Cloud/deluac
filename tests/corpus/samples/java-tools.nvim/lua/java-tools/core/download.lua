---@mod java-tools.download verified downloads
---
---@brief [[
---One way to fetch a file that is about to be run or unpacked: it goes to `<file>.part`,
---is checked against the checksum its source publishes, and only then is renamed to its
---final name. A failed, partial or tampered download leaves nothing behind, so a file
---that exists is a file that was checked.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---@class java-tools.download.Sum
---@field algo 'sha1'|'sha256'
---@field value? string The expected hex digest.
---@field url? string Where the source publishes it, used when there is no `value`.

---@class java-tools.download.Opts
---@field checksum? java-tools.download.Sum|java-tools.download.Sum[] Candidates, tried in order.
---@field unverified? boolean Skip the check, for a source that publishes none.
---@field max_time? integer Seconds, for big files.

local LENGTH = { sha1 = 40, sha256 = 64 }

local TOOLS = {
  sha256 = { { 'sha256sum' }, { 'shasum', '-a', '256' }, { 'openssl', 'dgst', '-sha256', '-r' } },
  sha1 = { { 'sha1sum' }, { 'shasum', '-a', '1' }, { 'openssl', 'dgst', '-sha1', '-r' } },
}

---The hex digest at the start of a published checksum file, like `<hash>  name`.
---@param text string|nil
---@param algo 'sha1'|'sha256'
---@return string|nil
function M.parse(text, algo)
  local hex = (text or ''):match('^%s*(%x+)')

  if hex and #hex == LENGTH[algo] then
    return hex:lower()
  end
end

---The digest of a file, computed by the system's own tool so a big file never loads into Neovim.
---@param path string
---@param algo 'sha1'|'sha256'
---@param cb fun(digest: string|nil, err: string|nil)
function M.digest(path, algo, cb)
  for _, tool in ipairs(TOOLS[algo]) do
    if vim.fn.executable(tool[1]) == 1 then
      local cmd = vim.list_extend(vim.deepcopy(tool), { path })

      require('java-tools.core.children').track(vim.system(cmd, { text = true }, function(res)
        vim.schedule(function()
          local digest = res.code == 0 and M.parse(res.stdout, algo) or nil
          cb(digest, not digest and ('could not compute the ' .. algo .. ' of ' .. path) or nil)
        end)
      end))

      return
    end
  end

  vim.schedule(function()
    cb(nil, ('no %ssum, shasum or openssl found to check the download'):format(algo))
  end)
end

---The checksums Maven repositories publish next to an artifact: SHA-256 where present, else SHA-1.
---@param url string The artifact URL.
---@return java-tools.download.Sum[]
function M.maven_sums(url)
  return { { algo = 'sha256', url = url .. '.sha256' }, { algo = 'sha1', url = url .. '.sha1' } }
end

---The first candidate that gives an expected digest.
---@param sums java-tools.download.Sum[]
---@param cb fun(algo: string|nil, expected: string|nil)
local function expected(sums, cb)
  local function try(i)
    local sum = sums[i]

    if not sum then
      return cb(nil, nil)
    end

    if sum.value then
      return cb(sum.algo, M.parse(sum.value, sum.algo))
    end

    if not sum.url then
      return try(i + 1)
    end

    util.http(sum.url, function(body)
      local hex = body and M.parse(body, sum.algo)

      if hex then
        cb(sum.algo, hex)
      else
        try(i + 1)
      end
    end)
  end

  try(1)
end

---Downloads `url` to `dest` and checks it. Calls back with an error, or nil when `dest` is the verified file.
---A mismatch or a missing checksum is an error: nothing is kept.
---@param url string
---@param dest string
---@param opts java-tools.download.Opts
---@param cb fun(err: string|nil)
function M.file(url, dest, opts, cb)
  local part = dest .. '.part'
  local name = vim.fs.basename(dest)

  local function fail(msg)
    os.remove(part)
    cb(msg)
  end

  local function publish()
    local ok, err = vim.uv.fs_rename(part, dest)

    if ok then
      cb(nil)
    else
      fail(err)
    end
  end

  vim.fn.mkdir(vim.fs.dirname(dest), 'p')
  os.remove(part)

  util.http(url, function(_, err)
    if err then
      return fail(err)
    end

    if opts.unverified then
      return publish()
    end

    local sums = opts.checksum or {}
    sums = sums.algo and { sums } or sums

    expected(sums, function(algo, want)
      if not algo or not want then
        return fail(('no checksum is published for %s, so it was not installed'):format(name))
      end

      M.digest(part, algo --[[@as 'sha1'|'sha256']], function(got, derr)
        if not got then
          return fail(derr)
        end

        if got ~= want then
          return fail(('%s did not match its %s checksum, so it was discarded'):format(name, algo:upper()))
        end

        publish()
      end)
    end)
  end, { output = part, max_time = opts.max_time or 1800 })
end

return M
