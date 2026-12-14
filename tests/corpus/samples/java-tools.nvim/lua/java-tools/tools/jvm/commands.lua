---@mod java-tools.tools.jvm.commands jcmd and jfr command lines
---
---@brief [[
---Builds the `jcmd` and `jfr` commands per Java version, and the folders under `.java-tools/`
---the files go to. Nothing here runs a command.
---
---Flight recordings need Java 11 or newer. Java 8 from 8u262 has `JFR.start` and `JFR.dump` in
---`jcmd` but no `jfr` tool, so a recording there is kept as a file and not summarised.
---Java 21 has `jfr view`. Older JDKs get the summary and the GC pause events of `jfr print`.
---@brief ]]

local M = {}

---Name of the recording java-tools starts.
M.RECORDING = 'java-tools'

---What a Java version does with flight recordings: `full` records and summarises, `file` records
---but has no `jfr` tool, nil can't record. Java 8 records from update 262.
---@param major integer|nil
---@param update? integer Update of Java 8, like 262.
---@return 'full'|'file'|nil
function M.recording(major, update)
  if not major or major >= 11 then
    return 'full'
  end

  return major == 8 and (not update or update >= 262) and 'file' or nil
end

function M.vm_version(jcmd, pid)
  return { jcmd, tostring(pid), 'VM.version' }
end

---The Java major and the update of Java 8 in the `JDK 25.0.1+8` line of `VM.version`, with
---`JDK 8.0_262` and `JDK 1.8.0_262` read as 8 and 262.
---@param text string
---@return integer|nil major
---@return integer|nil update
function M.parse_version(text)
  local v = text:match('\nJDK%s+([%w._+-]+)') or text:match('^JDK%s+([%w._+-]+)')

  if not v then
    return nil
  end

  local major = v:match('^1%.(%d+)') or v:match('^(%d+)')
  local update = v:match('_(%d+)')

  return tonumber(major), update and tonumber(update) or nil
end

---Whether `jfr view` exists.
---@param major integer|nil
---@return boolean
function M.has_view(major)
  return major == nil or major >= 21
end

---A file under `<root>/.java-tools/<kind>`, named by the time.
---@param root string
---@param kind 'jfr'|'dumps'
---@param ext string
---@param time? integer
---@return string
function M.artifact(root, kind, ext, time)
  return vim.fs.joinpath(root, '.java-tools', kind, os.date('%Y%m%d-%H%M%S', time) .. '.' .. ext)
end

---@param pid integer
---@param jcmd string
---@param ... string
---@return string[]
local function jcmd_of(jcmd, pid, ...)
  return { jcmd, tostring(pid), ... }
end

function M.record_start(jcmd, pid)
  return jcmd_of(jcmd, pid, 'JFR.start', 'name=' .. M.RECORDING, 'settings=profile')
end

function M.record_dump(jcmd, pid, file)
  return jcmd_of(jcmd, pid, 'JFR.dump', 'name=' .. M.RECORDING, 'filename=' .. file)
end

function M.record_stop(jcmd, pid)
  return jcmd_of(jcmd, pid, 'JFR.stop', 'name=' .. M.RECORDING)
end

function M.histogram(jcmd, pid)
  return jcmd_of(jcmd, pid, 'GC.class_histogram')
end

function M.heap_info(jcmd, pid)
  return jcmd_of(jcmd, pid, 'GC.heap_info')
end

function M.vm_flags(jcmd, pid)
  return jcmd_of(jcmd, pid, 'VM.flags')
end

function M.heap_dump(jcmd, pid, file)
  return jcmd_of(jcmd, pid, 'GC.heap_dump', file)
end

---The `jfr` commands that summarise a recording, each with the heading of its section.
---@param jfr string
---@param file string
---@param major integer|nil
---@return { title: string, cmd: string[] }[]
function M.summary(jfr, file, major)
  local out = { { title = 'Summary', cmd = { jfr, 'summary', file } } }

  if M.has_view(major) then
    table.insert(out, { title = 'Hot methods', cmd = { jfr, 'view', 'hot-methods', file } })
    table.insert(out, { title = 'Garbage collection', cmd = { jfr, 'view', 'gc', file } })
  else
    table.insert(out, {
      title = 'GC pauses',
      cmd = { jfr, 'print', '--events', 'jdk.GCPhasePause', file },
      pauses = true,
    })
  end

  return out
end

local TO_MS = { ns = 1e-6, ['us'] = 1e-3, ['µs'] = 1e-3, ms = 1, s = 1000 }

---Count, longest and total of the pauses `jfr print --events jdk.GCPhasePause` shows.
---@param text string
---@return string[] lines
function M.pause_lines(text)
  local count, longest, total = 0, 0, 0

  for n, unit in text:gmatch('duration = ([%d.,]+) (%S+)') do
    local ms = tonumber((n:gsub(',', '.'))) * (TO_MS[unit] or 1)
    count, total, longest = count + 1, total + ms, math.max(longest, ms)
  end

  if count == 0 then
    return { 'No GC pauses in the recording.' }
  end

  return {
    ('%d %s, %.1f ms in total, %.1f ms the longest.'):format(count, count == 1 and 'pause' or 'pauses', total, longest),
  }
end

return M
