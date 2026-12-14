---@mod java-tools.tools.maven.central Maven Central client
---
---@brief [[
---Searches Maven Central and reads artifact versions from `maven-metadata.xml`.
---Results are cached in memory and on disk (stdpath('cache')/java-tools/central)
---for a day, so completion and upgrade checks don't hit the network twice.
---
---The Maven and Gradle tools share it.
---@brief ]]

local cache = require('java-tools.tools.maven.central.cache')
local search = require('java-tools.tools.maven.central.search')
local releases = require('java-tools.tools.maven.central.versions')

local M = {
  SEARCH = search.SEARCH,
  REPO = releases.REPO,
  PORTAL = releases.PORTAL,
  cached = cache.cached,
  store = cache.store,
  encode = search.encode,
  rank = search.rank,
  search = search.search,
  versions_key = releases.versions_key,
  versions = releases.versions,
  latest_stable = releases.latest_stable,
  latest = releases.latest,
  boot_managed = releases.boot_managed,
  is_managed = releases.is_managed,
}

local inflight = {} ---@type table<string, boolean>

---Cached search results right away, or nil while a fetch runs in the background.
---For completion, which must never wait on the network.
---@param q string
---@param opts? { rows?: integer, packaging?: string }
---@param on_ready? fun() called when a fetch started here finishes
---@return java-tools.Artifact[]|nil
function M.peek_search(q, opts, on_ready)
  local key = 'peek-' .. q .. vim.inspect(opts or {})

  if inflight[key] then
    return nil
  end

  local result
  local sync = true

  inflight[key] = true
  M.search(q, function(r)
    inflight[key] = nil

    if sync then
      result = r
    elseif on_ready then
      on_ready()
    end
  end, opts)

  sync = false

  return result
end

---Cached versions right away, or nil while a fetch runs.
---@param g string
---@param a string
---@param on_ready? fun()
---@param repo? string
---@return string[]|nil
function M.peek_versions(g, a, on_ready, repo)
  local key = M.versions_key(g, a, repo)
  local hit = cache.cached(key, cache.DAY)

  if hit then
    return hit
  end

  if not inflight[key] then
    inflight[key] = true
    M.versions(g, a, function()
      inflight[key] = nil

      if on_ready then
        on_ready()
      end
    end, repo)
  end
end

---Runs `jobs` (functions taking a done callback) at most `limit` at a time.
---@param jobs fun(done: fun())[]
---@param limit integer
---@param on_done fun()
function M.parallel(jobs, limit, on_done)
  local next_i, running, finished = 1, 0, 0

  if #jobs == 0 then
    return on_done()
  end

  local function pump()
    while running < limit and next_i <= #jobs do
      local job = jobs[next_i]
      next_i = next_i + 1
      running = running + 1

      job(function()
        running = running - 1
        finished = finished + 1

        if finished == #jobs then
          on_done()
        else
          pump()
        end
      end)
    end
  end

  pump()
end

---Asks for a search term, searches live and lets the user pick an artifact and a version.
---Runs inside |java-tools.async| `run`.
---@param initial? string
---@return { g: string, a: string, v: string }|nil
function M.pick(initial)
  local async = require('java-tools.core.async')
  local ui = require('java-tools.core.ui')

  local width = 50

  -- Live search in a floating picker: results follow what you type.
  local art = async.await(function(done)
    require('java-tools.core.picker').live {
      title = 'Maven Central',
      default = initial,
      fetch = function(query, cb)
        M.search(query, cb)
      end,
      format = function(r)
        local id = r.g .. ':' .. r.a
        return id .. string.rep(' ', math.max(width - #id, 2)) .. (r.v or '')
      end,
      on_select = done,
      on_cancel = function()
        done(nil)
      end,
    }
  end)

  if not art then
    return nil
  end

  local versions = async.await(M.versions, art.g, art.a)

  if #versions == 0 then
    versions = { art.v }
  end

  local latest = M.latest_stable(versions)
  local v = ui.pick_one(versions, art.g .. ':' .. art.a .. ' version', function(x)
    return x == latest and (x .. '  (latest)') or x
  end)

  if not v then
    return nil
  end

  return { g = art.g, a = art.a, v = v }
end

return M
