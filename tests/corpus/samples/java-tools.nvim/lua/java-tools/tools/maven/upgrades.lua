---@mod java-tools.tools.maven.upgrades newer releases from Maven Central
---
---@brief [[
---What the Maven and Gradle upgrade actions have in common: asking Central for the
---latest release of every candidate, letting the user pick which ones to take and
---grouping the chosen ones by the file they change.
---@brief ]]

local async = require('java-tools.core.async')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local central = require('java-tools.tools.maven.central')
local semver = require('java-tools.core.version')

local M = {}

---Keeps the candidates with a newer release on Central, sorted by coordinate.
---Each kept candidate gets a `latest` field.
---@generic T: { current: string, latest?: string }
---@param candidates T[]
---@param coords fun(c: T): string, string group and artifact of a candidate
---@param cb fun(upgrades: T[])
function M.newer(candidates, coords, cb)
  local found, jobs = {}, {}

  for _, c in ipairs(candidates) do
    table.insert(jobs, function(done)
      local g, a = coords(c)

      central.latest(g, a, function(latest)
        if latest and semver.compare(latest, c.current) > 0 then
          c.latest = latest
          table.insert(found, c)
        end

        done()
      end, c.current)
    end)
  end

  central.parallel(jobs, 8, function()
    table.sort(found, function(x, y)
      local xg, xa = coords(x)
      local yg, ya = coords(y)

      return xg .. xa < yg .. ya
    end)
    cb(found)
  end)
end

---Groups upgrades by the file they edit.
---@param upgrades { file: string }[]
---@return table<string, { file: string }[]>
function M.by_file(upgrades)
  local by_file = {}

  for _, u in ipairs(upgrades) do
    by_file[u.file] = by_file[u.file] or {}
    table.insert(by_file[u.file], u)
  end

  return by_file
end

---Looks for newer releases and applies the ones the user picks. Major bumps start unchecked.
---@generic T: { current: string, latest: string }
---@param find fun(cb: fun(upgrades: T[]))
---@param label fun(u: T): string
---@param apply fun(picked: T[])
---@param after string what happens after the edit, for the message
function M.review(find, label, apply, after)
  util.notify('Checking Maven Central for newer versions…')

  find(function(upgrades)
    if #upgrades == 0 then
      util.notify('Everything is up to date')
      return
    end

    async.run(function()
      local picked = ui.pick_many(upgrades, ('Upgrades (%d)'):format(#upgrades), label, function(u)
        return semver.major(u.current) == semver.major(u.latest)
      end)

      if picked and #picked > 0 then
        apply(picked)
        util.notify(('Upgraded %d. %s'):format(#picked, after))
      end
    end)
  end)
end

return M
