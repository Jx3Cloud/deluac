---@mod java-tools.tools.jdk.impl JDK listing, switching and installing

local async = require('java-tools.core.async')
local buildfile = require('java-tools.tools.jdk.buildfile')
local progress = require('java-tools.core.progress')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

local function runtimes()
  return require('java-tools.core.runtimes')
end

---Forgets the cached JDK list so a new install shows up.
local function refresh_runtimes()
  local r = runtimes()

  if r.clear then
    r.clear()
  else
    package.loaded['java-tools.core.runtimes'] = nil
  end
end

local SDKMAN_INIT =
  vim.fs.joinpath(vim.env.SDKMAN_DIR or vim.fs.joinpath(vim.env.HOME or '', '.sdkman'), 'bin', 'sdkman-init.sh')

---@return boolean
function M.has_sdkman()
  return util.exists(SDKMAN_INIT)
end

---Runs an sdk command in bash and calls back with its output. The arguments are passed
---as arguments of the shell, never spliced into its script.
---@param args string[]
---@param cb fun(out: string|nil, err: string|nil)
local function sdk(args, cb)
  local script = 'export sdkman_auto_answer=true sdkman_colour_enable=false; source "$1"; shift; sdk "$@" < /dev/null'
  local cmd = vim.list_extend({ 'bash', '-c', script, 'java-tools-sdk', SDKMAN_INIT }, args)

  require('java-tools.core.children').track(vim.system(cmd, { text = true, env = { PAGER = 'cat' } }, function(res)
    vim.schedule(function()
      if res.code ~= 0 then
        cb(nil, vim.trim((res.stderr or '') .. (res.stdout or '')))
      else
        cb(res.stdout or '')
      end
    end)
  end))
end

-- Long-term support releases. The newest release joins them from SDKMAN or Adoptium.
local LTS = { 25, 21, 17, 11, 8 }

local RELEASE_FILE = vim.fs.joinpath(vim.fn.stdpath('cache') --[[@as string]], 'java-tools', 'java-release.json')
local DAY = 24 * 3600

---Newest generally available Java major in an `sdk list java` output. Pure.
---@param out string
---@return integer|nil
function M.newest_release(out)
  local newest

  for _, c in ipairs(buildfile.parse_sdk_list(out)) do
    if not require('java-tools.core.version').is_prerelease(c.id) and not c.id:match('[%.%+%-]ea[%.%-]') then
      newest = math.max(newest or 0, c.major)
    end
  end

  return newest
end

local refreshing = false

---Looks up the newest Java release in the background, at most once a day.
local function refresh_release()
  local cached = util.json(util.read_file(RELEASE_FILE))

  if refreshing or (cached and os.time() - (cached.at or 0) < DAY) then
    return
  end

  refreshing = true

  local function store(major)
    refreshing = false

    if major then
      pcall(util.write_file, RELEASE_FILE, vim.json.encode { at = os.time(), major = major })
    end
  end

  if M.has_sdkman() then
    sdk({ 'list', 'java' }, function(out)
      store(out and M.newest_release(out))
    end)
  else
    util.http('https://api.adoptium.net/v3/info/available_releases', function(body)
      local info = util.json(body)
      store(info and info.most_recent_feature_release)
    end)
  end
end

---Java majors worth offering, newest first: the newest release, the LTS ones and
---whatever is installed. Answers right away from the cache and refreshes it behind.
---@return integer[]
function M.majors()
  refresh_release()

  local set = {}

  for _, m in ipairs(LTS) do
    set[m] = true
  end

  local cached = util.json(util.read_file(RELEASE_FILE))

  if cached and cached.major then
    set[cached.major] = true
  end

  for _, j in ipairs(runtimes().find()) do
    set[j.major] = true
  end

  local list = vim.tbl_keys(set)
  table.sort(list, function(a, b)
    return a > b
  end)

  return list
end

---Shows the installed JDKs; picking one copies its home path.
function M.list()
  local jdks = runtimes().find()

  if #jdks == 0 then
    util.warn('No JDK found. :Java jdk install')
    return
  end

  vim.ui.select(jdks, {
    prompt = 'Installed JDKs',
    format_item = function(j)
      return ('Java %-3d %-14s %s'):format(j.major, j.version, j.path)
    end,
  }, function(j)
    if j then
      vim.fn.setreg('+', j.path)
      vim.fn.setreg('"', j.path)
      util.notify('Copied ' .. j.path)
    end
  end)
end

---Installs a JDK of a major version. With SDKMAN it offers the vendors; without, it
---downloads Eclipse Temurin from Adoptium into ~/.jdks.
---@param major integer
---@param cb? fun(ok: boolean)
function M.install(major, cb)
  cb = cb or function() end

  if M.has_sdkman() then
    sdk({ 'list', 'java' }, function(out, err)
      if not out then
        util.error('sdk list java failed: ' .. tostring(err))
        return cb(false)
      end

      -- An id comes from SDKMAN's output, so only plain identifiers are offered.
      local candidates = vim.tbl_filter(function(c)
        return c.major == major and c.id:match('^%w[%w._+-]*$') ~= nil
      end, buildfile.parse_sdk_list(out))

      if #candidates == 0 then
        util.error('SDKMAN has no Java ' .. major)
        return cb(false)
      end

      -- Temurin first, it's the usual pick.
      table.sort(candidates, function(a, b)
        local ta, tb = a.id:match('%-tem$') and 0 or 1, b.id:match('%-tem$') and 0 or 1

        if ta ~= tb then
          return ta < tb
        end

        return vim.version.cmp(a.version:match('^[%d.]+') or '0', b.version:match('^[%d.]+') or '0') > 0
      end)

      vim.ui.select(candidates, {
        prompt = 'Install Java ' .. major .. ' with SDKMAN',
        format_item = function(c)
          return ('%-16s %-20s %s%s'):format(c.vendor, c.version, c.id, c.installed and '  (installed)' or '')
        end,
      }, function(c)
        if not c then
          return cb(false)
        end

        local token = progress.begin('Installing Java ' .. c.id)

        -- `sdk install` asks to make it the default; keep the user's default.
        sdk({ 'install', 'java', c.id }, function(_, e)
          progress.finish(token, e and ('Java ' .. c.id .. ' failed') or ('Java ' .. c.id .. ' installed'), e ~= nil)

          if e and not e:find('already installed', 1, true) then
            util.error('sdk install failed: ' .. e)
            return cb(false)
          end

          refresh_runtimes()
          cb(true)
        end)
      end)
    end)

    return
  end

  require('java-tools.tools.jdk.temurin').install(major, function(ok)
    if ok then
      refresh_runtimes()
    end

    cb(ok)
  end)
end

---The build file the Java version lives in.
---@param root string
---@return string|nil path, 'maven'|'gradle'|nil kind
local function build_file(root)
  for _, name in ipairs { 'pom.xml', 'build.gradle.kts', 'build.gradle' } do
    local p = vim.fs.joinpath(root, name)

    if util.exists(p) then
      return p, name == 'pom.xml' and 'maven' or 'gradle'
    end
  end
end

---Writes the new version into the build file, through its buffer when it is open.
---@param path string
---@param kind 'maven'|'gradle'
---@param version string
---@return string|nil what
local function write_version(path, kind, version)
  local buf = vim.fn.bufnr(path)
  local loaded = buf ~= -1 and vim.api.nvim_buf_is_loaded(buf)
  local text = loaded and util.buf_text(buf) or util.read_file(path)

  if not text then
    return nil
  end

  local new, what

  if kind == 'maven' then
    new, what = buildfile.pom(text, version)
  else
    new, what = buildfile.gradle(text, version, path:match('%.kts$') ~= nil)
  end

  if new == text then
    return what
  end

  if loaded then
    vim.api.nvim_buf_set_lines(buf, 0, -1, false, util.lines(new))
    vim.api.nvim_buf_call(buf, function()
      vim.cmd('silent noautocmd write')
    end)
  else
    util.write_file(path, new)
  end

  return what
end

---Asks jdtls to reimport the build after the version changed.
---@param root string
---@param path string
local function reimport(root, path)
  local jdtls = require('java-tools.core.jdtls')
  local client

  for _, c in ipairs(vim.lsp.get_clients { name = jdtls.NAME }) do
    if c.root_dir == root then
      client = c
    end
  end

  if not client then
    return
  end

  ---@diagnostic disable-next-line: param-type-mismatch
  client:notify('java/projectConfigurationsUpdate', { identifiers = { { uri = vim.uri_from_fname(path) } } })
  jdtls.push_settings()
end

---Sets the Java version of the current project, installing the JDK when missing.
---@param version? string
function M.set(version)
  local jdtls = require('java-tools.core.jdtls')
  local root =
    jdtls.root(vim.api.nvim_buf_get_name(0) ~= '' and vim.api.nvim_buf_get_name(0) or (vim.fn.getcwd() .. '/x'))
  local path, kind = build_file(root)

  if not path or not kind then
    util.warn('No pom.xml or build.gradle in ' .. root)
    return
  end

  async.run(function()
    local installed = {}

    for _, j in ipairs(runtimes().find()) do
      installed[j.major] = installed[j.major] or j
    end

    if not version then
      local current = require('java-tools.core.project').get(root).java_version
      local majors = M.majors()

      local pick = ui.pick_one(majors, 'Java version for ' .. vim.fs.basename(root), function(m)
        local mark = tostring(m) == current and '  (current)' or ''
        local have = installed[m] and ('installed ' .. installed[m].version) or 'not installed'
        return ('Java %-3d %s%s'):format(m, have, mark)
      end)

      if not pick then
        return
      end

      version = tostring(pick)
    end

    local major = require('java-tools.core.version').java(version)

    if not major then
      util.error('Not a Java version: ' .. version)
      return
    end

    if not installed[major] then
      if not ui.confirm('Java ' .. major .. ' is not installed. Install it now?') then
        return
      end

      local ok = async.await(M.install, major)

      if not ok then
        return
      end
    end

    local what = write_version(path, kind, major <= 8 and ('1.' .. major) or tostring(major))
    require('java-tools.core.project').clear()
    reimport(root, path)
    util.notify(
      ('%s now builds with Java %d (%s in %s)'):format(vim.fs.basename(root), major, what or '?', vim.fs.basename(path))
    )
  end)
end

return M
