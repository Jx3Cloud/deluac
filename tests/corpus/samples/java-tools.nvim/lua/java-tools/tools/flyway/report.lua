---@mod java-tools.tools.flyway.report what Flyway said
---
---@brief [[
---Reads the output of flyway info, validate, migrate and clean, from Maven or Gradle,
---into the state of each migration: applied, pending, failed, or applied with a
---checksum that no longer matches the file.
---@brief ]]

local M = {}

---@class java-tools.flyway.Row
---@field version string
---@field description string
---@field state string Success, Pending, Failed, Missing, Outdated, ... as Flyway names it
---@field installed string|nil

---@class java-tools.flyway.Report
---@field rows java-tools.flyway.Row[] From the info table, in order.
---@field mismatches table<string, { applied: string, resolved: string }> By version.
---@field failed table<string, string> Message by version, from a migrate that failed.
---@field applied integer|nil How many migrations a migrate applied.
---@field clean_disabled boolean
---@field error string|nil The first error line, for anything else that went wrong.

---Removes ANSI colors, carriage returns and the Maven `[INFO]` style prefix.
---@param line string
---@return string
local function plain(line)
  line = line:gsub('\27%[[%d;?]*[%a]', ''):gsub('\r', '')
  return (line:gsub('^%[%u+%]%s?', ''))
end

---Cells of a `| a | b |` table row, trimmed.
---@param line string
---@return string[]
local function cells(line)
  local out = {}

  for cell in line:sub(2):gmatch('([^|]*)|') do
    table.insert(out, vim.trim(cell))
  end

  return out
end

---@param lines string[]
---@return java-tools.flyway.Report
function M.parse(lines)
  local report = { rows = {}, mismatches = {}, failed = {}, clean_disabled = false }
  local header, mismatch, failing

  for _, raw in ipairs(lines) do
    local line = plain(raw)

    if line:match('^|') then
      local row = cells(line)

      if vim.list_contains(row, 'Version') and vim.list_contains(row, 'State') then
        header = row
      elseif header then
        local r = {}

        for i, name in ipairs(header) do
          r[name] = row[i]
        end

        if r.Version and r.State then
          table.insert(report.rows, {
            version = r.Version,
            description = r.Description or '',
            state = r.State,
            installed = (r['Installed On'] or '') ~= '' and r['Installed On'] or nil,
          })
        end
      end
    end

    local version = line:match('[Cc]hecksum mismatch for migration version (%S+)')

    if version then
      mismatch = { applied = '', resolved = '' }
      report.mismatches[version] = mismatch
    elseif mismatch and line:match('^%->%s*Applied to database') then
      mismatch.applied = line:match(':%s*(%S+)%s*$') or ''
    elseif mismatch and line:match('^%->%s*Resolved locally') then
      mismatch.resolved = line:match(':%s*(%S+)%s*$') or ''
      mismatch = nil
    end

    -- Migration of schema "public" to version "3 - broken" failed! Changes successfully rolled back.
    local failed = line:match('to version "([^"%s]+)[^"]*" failed')

    if failed then
      failing = failed
      report.failed[failed] = 'failed'
    elseif failing and line:match('^Message%s*:') then
      report.failed[failing] = vim.trim(line:match('^Message%s*:%s*(.*)$'))
      failing = nil
    end

    local applied = line:match('Successfully applied (%d+) migration')

    if applied then
      report.applied = tonumber(applied)
    end

    if line:find('clean as it has been disabled', 1, true) then
      report.clean_disabled = true
    end

    if not report.error and line:match('^Failed to execute goal') then
      report.error = line:match('Exception: (.*)$') or line
    elseif not report.error and line:match("^Execution failed for task '[^']*flyway") then
      report.error = line
    end
  end

  -- Flyway marks a failed migration in the history on databases without
  -- transactional DDL. On Postgres the migration rolls back and info calls it pending.
  for _, r in ipairs(report.rows) do
    if r.state == 'Failed' and not report.failed[r.version] then
      report.failed[r.version] = 'failed'
    end
  end

  return report
end

---One line for the notification after a run.
---@param report java-tools.flyway.Report
---@return string
function M.summary(report)
  local counts = { applied = 0, pending = 0 }

  for _, r in ipairs(report.rows) do
    if r.state == 'Success' then
      counts.applied = counts.applied + 1
    elseif r.state == 'Pending' then
      counts.pending = counts.pending + 1
    end
  end

  local parts = { ('%d applied, %d pending'):format(counts.applied, counts.pending) }
  local failed = vim.tbl_count(report.failed)
  local mismatched = vim.tbl_count(report.mismatches)

  if failed > 0 then
    table.insert(parts, ('%d failed'):format(failed))
  end

  if mismatched > 0 then
    table.insert(parts, ('%d checksum mismatch%s'):format(mismatched, mismatched == 1 and '' or 'es'))
  end

  return 'Flyway: ' .. table.concat(parts, ', ')
end

return M
