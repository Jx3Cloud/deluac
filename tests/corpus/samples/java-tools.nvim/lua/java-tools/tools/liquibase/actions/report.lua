---@mod java-tools.tools.liquibase.actions.report what Liquibase said
---
---@brief [[
---Reads the output of liquibase status, validate, update and rollback, from Maven or
---Gradle. Change sets are keyed `id::author`, since the path Liquibase prints is
---relative to its search path and not to the project.
---@brief ]]

local M = {}

---@class java-tools.liquibase.Report
---@field status_ok boolean status ran, so every change set not pending is applied
---@field pending table<string, true>
---@field ran table<string, true> Applied by the run this report reads.
---@field unknown table<string, true> Change sets the history could not place: they run more than once or only in some
---contexts.
---@field failed table<string, string> Reason by change set.
---@field mismatches table<string, { was: string, now: string }>
---@field error string|nil

---`path::id::author` to `id::author`.
---@param ref string
---@return string
local function key(ref)
  local id, author = ref:match('::(.-)::([^:]+)$')
  return id and (id .. '::' .. author) or ref
end

---@param line string
---@return string
local function plain(line)
  line = line:gsub('\27%[[%d;?]*[%a]', ''):gsub('\r', '')
  return (line:gsub('^%[%u+%]%s?', ''))
end

---@param lines string[]
---@return java-tools.liquibase.Report
function M.parse(lines)
  local report = { status_ok = false, pending = {}, ran = {}, unknown = {}, failed = {}, mismatches = {} }
  local in_pending = false
  local failing

  for _, raw in ipairs(lines) do
    local line = plain(raw)
    local ref = line:match('^%s+(%S+::%S+::%S+)%s*$')

    if line:match('^%d+ change ?sets? ha[sv]e? not been applied') then
      in_pending = true
      report.status_ok = true
    elseif line:match('is up to date%s*$') then
      report.status_ok = true
    elseif in_pending and ref then
      report.pending[key(ref)] = true
    else
      in_pending = false
    end

    local changed, was, now = line:match('(%S+::%S+::%S+) was: (%S+) but is now: (%S+)')

    if changed then
      report.mismatches[key(changed)] = { was = was, now = now }
    end

    local ok = line:match('^ChangeSet (%S+::%S+::%S+) ran successfully')
      or line:match('^Running Changeset: (%S+::%S+::%S+)')

    if ok then
      report.ran[key(ok)] = true
    end

    local bad = line:match('Migration failed for changeset (%S+::%S+::[^:%s]+)')
      or line:match('^ChangeSet (%S+::%S+::%S+) encountered an exception')

    if bad then
      failing = key(bad)
      report.failed[failing] = report.failed[failing] or 'failed'
    elseif failing and line:match('^%s*Reason:') then
      report.failed[failing] = vim.trim(line:match('Reason:%s*(.*)$'):gsub('^[%w.]+Exception:%s*', ''))
      failing = nil
    elseif failing and line:match('^[%w.]+Exception: ') and report.failed[failing] == 'failed' then
      report.failed[failing] = vim.trim((line:gsub('^[%w.]+Exception:%s*', '')))
    end

    if
      not report.error and (line:match('^Failed to execute goal') or line:match('^Unexpected error running Liquibase:'))
    then
      report.error = line
    end
  end

  for k in pairs(report.failed) do
    report.ran[k] = nil
  end

  return report
end

---The change sets the history command lists, from its table rows.
---@param lines string[]
---@return table<string, true>
function M.history(lines)
  local applied = {}
  local in_table = false

  for _, raw in ipairs(lines) do
    local cols = vim.split(plain(raw), '|', { plain = true })

    if #cols == 8 and cols[1] == '' and cols[8] == '' then
      local id, author = vim.trim(cols[6]), vim.trim(cols[5])

      if id == 'Changeset ID' then
        in_table = true
      elseif in_table then
        applied[id .. '::' .. author] = true
      end
    end
  end

  return applied
end

---Fills in what a blocked status could not say, from the history table: what the
---changelogs hold and the history lacks is pending, the rest is applied. A change set
---that runs more than once or only in some contexts may be missing from the history
---and still be up to date, so it stays unknown.
---@param report java-tools.liquibase.Report
---@param applied table<string, true>
---@param changesets { id: string, author: string, volatile?: boolean }[]
function M.with_history(report, applied, changesets)
  report.status_ok = true

  for _, cs in ipairs(changesets) do
    local k = cs.id .. '::' .. cs.author

    if not applied[k] then
      report[cs.volatile and 'unknown' or 'pending'][k] = true
    end
  end
end

---Whether status stopped on checksums, so the history can fill in for it.
---@param report java-tools.liquibase.Report
---@return boolean
function M.blocked(report)
  return not report.status_ok and next(report.mismatches) ~= nil
end

---State of one change set: 'applied', 'pending', 'failed', 'mismatch' or nil when unknown.
---@param report java-tools.liquibase.Report
---@param id string
---@param author string
---@return string|nil state, string|nil detail
function M.state_of(report, id, author)
  local k = id .. '::' .. author
  local m = report.mismatches[k]

  if m then
    return 'mismatch', ('checksum mismatch: %s in the database, %s here'):format(m.was, m.now)
  elseif report.failed[k] then
    return 'failed', 'failed: ' .. report.failed[k]
  elseif report.pending[k] then
    return 'pending', 'pending'
  elseif report.unknown[k] then
    return nil
  elseif report.status_ok or report.ran[k] then
    return 'applied', 'applied'
  end
end

---One line for the notification after a run.
---@param report java-tools.liquibase.Report
---@param changesets { id: string, author: string }[]
---@return string
function M.summary(report, changesets)
  local counts = {}

  for _, cs in ipairs(changesets) do
    local state = M.state_of(report, cs.id, cs.author) or 'unknown'
    counts[state] = (counts[state] or 0) + 1
  end

  local parts = {}

  for _, state in ipairs { 'applied', 'pending', 'failed', 'mismatch', 'unknown' } do
    if counts[state] then
      table.insert(parts, ('%d %s'):format(counts[state], state == 'mismatch' and 'checksum mismatch' or state))
    end
  end

  return 'Liquibase: ' .. (#parts > 0 and table.concat(parts, ', ') or 'no change sets')
end

return M
