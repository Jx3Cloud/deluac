---@mod java-tools.tools.jvm.presets VM option presets
---
---@brief [[
---Two sets of VM options for a run configuration, both writing under `<project>/.java-tools/`:
---
---  - the OOM preset, a heap dump when memory runs out and an exit afterwards, which toggles
---    off when it is already there
---  - the GC log preset: `-Xlog:gc*` on Java 9 and newer, the `-XX:+PrintGCDetails` family on 8,
---    skipped when the options already have `-Xlog` or `-Xloggc`
---
---The functions take and give option words, so the run tool's `vm_options` string stays one
---place that joins them (see |java-tools.tools.jvm.flags|).
---@brief ]]

local M = {}

---@param root string
---@return string
function M.dumps_dir(root)
  return vim.fs.joinpath(root, '.java-tools', 'dumps')
end

---@param root string
---@return string
function M.gc_log(root)
  return vim.fs.joinpath(root, '.java-tools', 'gc.log')
end

---The OOM options.
---@param root string
---@return string[]
function M.oom(root)
  return {
    '-XX:+HeapDumpOnOutOfMemoryError',
    '-XX:HeapDumpPath=' .. M.dumps_dir(root),
    '-XX:+ExitOnOutOfMemoryError',
  }
end

---The GC log options of a Java version.
---@param root string
---@param major integer
---@return string[]
function M.gc(root, major)
  local file = M.gc_log(root)

  if major >= 9 then
    return { ('-Xlog:gc*:file=%s:time,uptime,level,tags:filecount=5,filesize=10m'):format(file) }
  end

  return { '-XX:+PrintGCDetails', '-XX:+PrintGCDateStamps', '-Xloggc:' .. file }
end

---The name of an option, `HeapDumpPath` for `-XX:HeapDumpPath=/x`, so a flag counts as there whatever its value.
---@param option string
---@return string
local function name(option)
  return option:match('^%-XX:[+-]?([%w_]+)') or option:match('^(%-[^=:]+)') or option
end

---Adds the OOM options that are missing, or removes them all when every one is there.
---@param words string[]
---@param wanted string[]
---@return string[] words
---@return 'added'|'removed' what
function M.toggle(words, wanted)
  local have = {}

  for _, w in ipairs(words) do
    have[name(w)] = true
  end

  local missing = vim.tbl_filter(function(o)
    return not have[name(o)]
  end, wanted)

  if #missing > 0 then
    return vim.list_extend(vim.deepcopy(words), missing), 'added'
  end

  local drop = {}

  for _, o in ipairs(wanted) do
    drop[name(o)] = true
  end

  return vim.tbl_filter(function(w)
    return not drop[name(w)]
  end, words), 'removed'
end

---Whether the options already log GC, with `-Xlog` or `-Xloggc`.
---@param words string[]
---@return boolean
function M.has_gc_log(words)
  return vim.iter(words):any(function(w)
    return vim.startswith(w, '-Xlog')
  end)
end

return M
