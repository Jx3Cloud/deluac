---@mod java-tools.components what java-tools downloads
---
---@brief [[
---The servers and bundles `install` fetches, with where each one comes from and the
---checksum its source publishes. Every download goes through `download`, so a file is
---verified before it is unpacked or run, and every archive through `archive`.
---@brief ]]

local archive = require('java-tools.core.archive')
local download = require('java-tools.core.download')
local semver = require('java-tools.core.version')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.Component
---@field name string
---@field desc string
---@field version string
---@field latest fun(cb: fun(version: string|nil))
---@field fetch fun(version: string, dest: string, cb: fun(err: string|nil))
---@field check fun(dir: string): boolean True when the install looks complete.
---@field on_demand? boolean Installed the first time a tool needs it, not on the first Java buffer.

local OPENVSX = 'https://open-vsx.org/api/'
local LEMMINX = 'https://repo.eclipse.org/content/repositories/lemminx-releases/org/eclipse/lemminx/'
local JDTLS = 'https://download.eclipse.org/jdtls/milestones/'

---Unpacks a downloaded archive and moves what it holds into `dest`. The archive is deleted either way.
---@param file string
---@param members string[]|nil
---@param pick fun(tmp: string): string, string Source and destination to move.
---@param cb fun(err: string|nil)
local function unpack_into(file, members, pick, cb)
  archive.extract(file, members, function(tmp, err)
    os.remove(file)

    if not tmp then
      return cb(err)
    end

    local from, to = pick(tmp)
    local moved = archive.move(from, to)
    vim.fn.delete(tmp, 'rf')
    cb(moved)
  end)
end

---A .vsix from Open VSX: the extension's metadata names the file and its SHA-256.
---Only its `extension/` folder is kept.
local function fetch_vsix(publisher, name)
  return function(version, dest, cb)
    util.http(('%s%s/%s/%s'):format(OPENVSX, publisher, name, version), function(body, err)
      local files = (util.json(body) or {}).files or {}

      if not files.download then
        return cb(err or ('Open VSX has no download for ' .. name .. ' ' .. version))
      end

      local file = dest .. '.vsix'

      download.file(files.download, file, { checksum = { algo = 'sha256', url = files.sha256 } }, function(derr)
        if derr then
          return cb(derr)
        end

        unpack_into(file, { 'extension/*' }, function(tmp)
          return vim.fs.joinpath(tmp, 'extension'), vim.fs.joinpath(dest, 'extension')
        end, cb)
      end)
    end)
  end
end

local function latest_vsix(publisher, name)
  return function(cb)
    util.http(OPENVSX .. publisher .. '/' .. name, function(body)
      local data = util.json(body)

      if not data or not data.allVersions then
        return cb(nil)
      end

      local best

      for v in pairs(data.allVersions) do
        -- Nightly builds have a date as the patch number, like 2.5.2026120300.
        local patch = v:match('^%d+%.%d+%.(%d+)$')

        if patch and #patch < 8 and (not best or semver.compare(v, best) > 0) then
          best = v
        end
      end

      cb(best)
    end)
  end
end

---A jar from a Maven repository, checked against the checksum published next to it.
local function fetch_jar(url_of, jar)
  return function(version, dest, cb)
    local url = url_of(version)

    download.file(url, vim.fs.joinpath(dest, jar), { checksum = download.maven_sums(url) }, cb)
  end
end

local function has_glob(dir, pattern)
  return #vim.fn.glob(vim.fs.joinpath(dir, pattern), true, true) > 0
end

---Whether a file is there. A half-downloaded `.part` never counts, it has another name.
local function has_file(name)
  return function(dir)
    return util.exists(vim.fs.joinpath(dir, name))
  end
end

---@type java-tools.Component[]
M.list = {
  {
    name = 'jdtls',
    desc = 'Eclipse JDT Language Server',
    version = '1.63.0',
    latest = function(cb)
      util.http(JDTLS, function(body)
        local best

        for v in (body or ''):gmatch('>(%d+%.%d+%.%d+)/?<') do
          if not best or vim.version.cmp(v, best) > 0 then
            best = v
          end
        end

        cb(best)
      end)
    end,
    fetch = function(version, dest, cb)
      local base = JDTLS .. version .. '/'

      util.http(base .. 'latest.txt', function(body, err)
        local name = body and vim.trim(body)

        if not name or not name:match('^[%w][%w._+-]*%.tar%.gz$') then
          return cb(err or 'latest.txt does not name a tar.gz')
        end

        local file = dest .. '.tar.gz'

        download.file(
          base .. name,
          file,
          { checksum = { algo = 'sha256', url = base .. name .. '.sha256' } },
          function(derr)
            if derr then
              return cb(derr)
            end

            unpack_into(file, nil, function(tmp)
              return tmp, dest
            end, cb)
          end
        )
      end)
    end,
    check = function(dir)
      return has_glob(dir, 'plugins/org.eclipse.equinox.launcher_*.jar')
    end,
  },
  {
    name = 'lombok',
    desc = 'Project Lombok agent',
    version = '1.18.48',
    latest = function(cb)
      util.http('https://repo1.maven.org/maven2/org/projectlombok/lombok/maven-metadata.xml', function(body)
        cb(semver.maven_release(body))
      end)
    end,
    fetch = fetch_jar(function(version)
      return ('https://repo1.maven.org/maven2/org/projectlombok/lombok/%s/lombok-%s.jar'):format(version, version)
    end, 'lombok.jar'),
    check = has_file('lombok.jar'),
  },
  {
    name = 'java_debug',
    desc = 'Java debug adapter (vscode-java-debug)',
    version = '0.60.0',
    latest = latest_vsix('vscjava', 'vscode-java-debug'),
    fetch = fetch_vsix('vscjava', 'vscode-java-debug'),
    check = function(dir)
      return has_glob(dir, 'extension/server/com.microsoft.java.debug.plugin-*.jar')
    end,
  },
  {
    name = 'java_test',
    desc = 'Java test runner (vscode-java-test)',
    version = '0.47.0',
    latest = latest_vsix('vscjava', 'vscode-java-test'),
    fetch = fetch_vsix('vscjava', 'vscode-java-test'),
    check = function(dir)
      return has_glob(dir, 'extension/server/*.jar')
    end,
  },
  {
    name = 'lemminx',
    desc = 'LemMinX XML Language Server',
    on_demand = true,
    version = '0.40.0',
    latest = function(cb)
      util.http(LEMMINX .. 'org.eclipse.lemminx/maven-metadata.xml', function(body)
        cb(semver.maven_release(body))
      end)
    end,
    fetch = fetch_jar(function(version)
      return ('%sorg.eclipse.lemminx/%s/org.eclipse.lemminx-%s-uber.jar'):format(LEMMINX, version, version)
    end, 'lemminx.jar'),
    check = has_file('lemminx.jar'),
  },
  {
    name = 'spring_boot',
    desc = 'Spring Boot Language Server (vscode-spring-boot)',
    on_demand = true,
    version = '2.4.1',
    latest = latest_vsix('VMware', 'vscode-spring-boot'),
    fetch = fetch_vsix('VMware', 'vscode-spring-boot'),
    check = function(dir)
      return has_glob(dir, 'extension/language-server/*.jar') or has_glob(dir, 'extension/language-server/BOOT-INF')
    end,
  },
}

return M
