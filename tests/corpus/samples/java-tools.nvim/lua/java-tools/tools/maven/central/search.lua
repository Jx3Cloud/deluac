---@mod java-tools.tools.maven.central.search searching Maven Central
---
---@brief [[
---Turns what a person typed into Solr queries, runs them against Central and ranks the
---artifacts so the one they most likely meant comes first.
---@brief ]]

local cache = require('java-tools.tools.maven.central.cache')
local util = require('java-tools.core.util')
local version = require('java-tools.core.version')

local M = {}

M.SEARCH = 'https://central.sonatype.com/solrsearch/select'

---@class java-tools.Artifact
---@field g string groupId
---@field a string artifactId
---@field v string latest version
---@field p? string packaging

---URL-encodes a query value.
---@param s string
---@return string
function M.encode(s)
  return (s:gsub('[^%w%-._~]', function(c)
    return ('%%%02X'):format(c:byte())
  end))
end

---Whether a group or artifact id from a response is made of plain characters only.
---@param id any
---@return boolean
function M.plain(id)
  return type(id) == 'string' and id:match('^[%w][%w._-]*$') ~= nil
end

---Sorts search results so the artifact you most likely meant comes first: every word
---in it, the group named by the first word, no test or sample artifacts, shorter names.
---@param results java-tools.Artifact[]
---@param words string[]
function M.rank(results, words)
  local function score(r)
    local coord = (r.g .. ':' .. r.a):lower()
    local s = 0

    if r.a:lower() == table.concat(words, '-') then
      s = s + 30
    end

    for _, w in ipairs(words) do
      if coord:find(w, 1, true) then
        s = s + 10
      end
    end

    -- The project's own group, like org.springdoc for springdoc, beats forks.
    local group = r.g:lower()

    if group:match('^%a+%.' .. words[1] .. '$') then
      s = s + 20
    elseif group == words[1] or group:match('%.' .. words[1] .. '$') or group:match('^' .. words[1] .. '%.') then
      s = s + 15
    elseif group:find(words[1], 1, true) then
      s = s + 5
    end

    -- Current releases beat abandoned lines: springdoc 3.x over the old 1.x core.
    local major = version.major(r.v) or 0
    s = s + math.min(major, 3)

    -- Real projects own short groups. Repackages and personal forks live in long ones.
    if group:match('^io%.github%.') or group:match('^com%.github%.') then
      s = s - 8
    end

    -- A plugin's repackaged copy is never the dependency you want.
    if group:find('plugin', 1, true) then
      s = s - 20
    end

    s = s - #group / 8

    if r.a:find('starter', 1, true) then
      s = s + 2
    end

    if r.a:match('%-tests?$') or r.a:match('%-samples?$') or r.a:match('%-demo$') then
      s = s - 20
    end

    return s - #r.a / 10
  end

  for _, r in ipairs(results) do
    r.score = score(r)
  end

  table.sort(results, function(x, y)
    return x.score > y.score
  end)
end

---Runs one Solr query, from the day-long cache when it's there.
---@param query string
---@param rows integer
---@param cb fun(results: java-tools.Artifact[], err: string|nil)
local function fetch(query, rows, cb)
  local key = 'search-' .. query .. '-' .. rows
  local hit = cache.cached(key, cache.DAY)

  if hit then
    return cb(vim.deepcopy(hit))
  end

  local url = ('%s?q=%s&rows=%d&wt=json'):format(M.SEARCH, M.encode(query), rows)

  util.http(url, function(body, err)
    if err then
      return cb({}, err)
    end

    local out = {}

    for _, d in ipairs(vim.tbl_get(util.json(body) or {}, 'response', 'docs') or {}) do
      local v = d.latestVersion or d.v

      -- These go into poms and build scripts, so only plain coordinates are kept.
      if M.plain(d.g) and M.plain(d.a) and (v == nil or version.safe(v)) then
        table.insert(out, { g = d.g, a = d.a, v = v, p = d.p })
      end
    end

    cache.store(key, out)
    cb(vim.deepcopy(out))
  end)
end

---The Solr queries for what a person typed.
---@param q string
---@return string[] queries, string[] words
local function queries_for(q)
  -- `group:artifact` typed by a person, but not a Solr field query like `g:x` or `a:*y*`.
  local g, a = q:match('^([%w._-]+):([%w._-]*)$')

  if g and not vim.list_contains({ 'g', 'a', 'p', 'v', 'id' }, g) then
    return { 'g:' .. g .. (a ~= '' and (' AND a:' .. a .. '*') or '') }, {}
  end

  if q:find(':', 1, true) then
    return { q }, {}
  end

  local words = {}

  for w in q:lower():gmatch('[^%s%-]+') do
    table.insert(words, w)
  end

  -- Central answers 400 to several words and nothing to hyphenated names, so
  -- `springdoc webmvc` becomes an artifact wildcard.
  if #words > 1 then
    return { 'a:*' .. table.concat(words, '*') .. '*' }, words
  end

  -- One word: exact artifact names find org.postgresql:postgresql, the plain
  -- query finds everything related.
  return { 'a:' .. words[1], words[1] }, words
end

---Searches Central. `q` can be words, `g:group`, `a:artifact` or `group:artifact`.
---Results are ranked so the artifact you most likely meant comes first.
---@param q string
---@param cb fun(results: java-tools.Artifact[], err: string|nil)
---@param opts? { rows?: integer, packaging?: string }
function M.search(q, cb, opts)
  opts = opts or {}
  q = vim.trim(q)

  if q == '' then
    return cb {}
  end

  local queries, words = queries_for(q)
  local rows = opts.rows or 30
  local left = #queries
  local merged, seen, failure = {}, {}, nil

  for _, query in ipairs(queries) do
    if opts.packaging then
      query = 'p:' .. opts.packaging .. ' AND ' .. query
    end

    fetch(query, rows, function(results, err)
      failure = failure or err

      for _, r in ipairs(results) do
        local id = r.g .. ':' .. r.a

        if not seen[id] then
          seen[id] = true
          table.insert(merged, r)
        end
      end

      left = left - 1

      if left == 0 then
        if #words > 0 then
          M.rank(merged, words)
        end

        cb(merged, #merged == 0 and failure or nil)
      end
    end)
  end
end

return M
