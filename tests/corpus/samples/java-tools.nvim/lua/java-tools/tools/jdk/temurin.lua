---@mod java-tools.tools.jdk.temurin Eclipse Temurin from Adoptium
---
---@brief [[
---Downloads the latest Temurin JDK of a major version into ~/.jdks. Adoptium's asset
---listing names the archive and its SHA-256, and the archive is checked against it before
---it is unpacked.
---@brief ]]

local archive = require('java-tools.core.archive')
local download = require('java-tools.core.download')
local progress = require('java-tools.core.progress')
local util = require('java-tools.core.util')

local M = {}

---The listing URL of the newest GA JDK of a major, for this machine.
---@param major integer
---@return string
function M.assets_url(major)
  local arch = ({ x86_64 = 'x64', aarch64 = 'aarch64', arm64 = 'aarch64' })[vim.uv.os_uname().machine] or 'x64'
  local os_name = vim.fn.has('mac') == 1 and 'mac' or 'linux'

  local url = 'https://api.adoptium.net/v3/assets/latest/%d/hotspot?architecture=%s&image_type=jdk&os=%s&vendor=eclipse'

  return url:format(major, arch, os_name)
end

---The archive and its checksums out of an asset listing.
---@param body string|nil
---@return { link: string, sums: java-tools.download.Sum[] }|nil
function M.pick(body)
  local package = vim.tbl_get(util.json(body) or {}, 1, 'binary', 'package')

  if not package or not package.link then
    return nil
  end

  return {
    link = package.link,
    sums = {
      { algo = 'sha256', value = package.checksum },
      { algo = 'sha256', url = package.checksum_link },
    },
  }
end

---Installs Temurin `major` into ~/.jdks/temurin-<major>.
---@param major integer
---@param cb fun(ok: boolean)
function M.install(major, cb)
  local token = progress.begin('Downloading Temurin ' .. major)

  local function done(ok, msg)
    progress.finish(token, msg, not ok)

    if not ok then
      util.error(msg)
    end

    cb(ok)
  end

  util.http(M.assets_url(major), function(body, err)
    local asset = M.pick(body)

    if not asset then
      return done(false, 'Could not look up Temurin ' .. major .. ': ' .. tostring(err or 'no download listed'))
    end

    local dest = vim.fs.joinpath(vim.env.HOME or '', '.jdks', 'temurin-' .. major)
    local file = dest .. '.tar.gz'

    download.file(asset.link, file, { checksum = asset.sums }, function(derr)
      if derr then
        return done(false, 'Could not download Temurin ' .. major .. ': ' .. derr)
      end

      archive.extract(file, nil, function(tmp, xerr)
        os.remove(file)

        local top = tmp and archive.single_folder(tmp)

        if not top then
          vim.fn.delete(tmp or '', 'rf')
          return done(false, 'Unpacking Temurin ' .. major .. ' failed: ' .. tostring(xerr or 'unexpected layout'))
        end

        vim.fn.delete(dest, 'rf')
        local moved = archive.move(vim.fs.joinpath(tmp, top), dest)
        vim.fn.delete(tmp, 'rf')

        done(
          not moved,
          moved and ('Unpacking Temurin ' .. major .. ' failed: ' .. moved) or ('Temurin ' .. major .. ' installed')
        )
      end)
    end)
  end)
end

return M
