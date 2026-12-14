---@mod java-tools.tools.jvm.flags stale JVM flags
---
---@brief [[
---One table of the JVM flags that stopped working, with the Java version each one broke on, and
---a lint of a run configuration's VM options against it. A flag the JVM won't start with is an
---error. A flag it ignores or warns about is a warning. Each flag has the option that replaces it,
---or none, and then the fix removes it.
---@brief ]]

local configs = require('java-tools.tools.run.configs')

local M = {}

---@class java-tools.jvm.Flag
---@field pattern string Lua pattern of the whole option.
---@field since integer First Java major where the flag is a problem.
---@field level 'error'|'warn'
---@field message string Takes the option and the Java major.
---@field replace? string Replacement, `%1` is the first capture of `pattern`. None removes the option.

local GC_LOG = '%s is deprecated since Java 9 and Java %d warns about it. Use -Xlog instead.'

---@type java-tools.jvm.Flag[]
M.FLAGS = {
  {
    pattern = '^%-XX:%+UseConcMarkSweepGC$',
    since = 14,
    level = 'error',
    message = "%s was removed in Java 14, so Java %d won't start with it.",
    replace = '-XX:+UseG1GC',
  },
  { pattern = '^%-XX:%+PrintGCDetails$', since = 9, level = 'warn', message = GC_LOG, replace = '-Xlog:gc*' },
  { pattern = '^%-XX:%+PrintGCTimeStamps$', since = 9, level = 'warn', message = GC_LOG, replace = '-Xlog:gc*' },
  { pattern = '^%-XX:%+PrintGCDateStamps$', since = 9, level = 'warn', message = GC_LOG, replace = '-Xlog:gc*' },
  { pattern = '^%-Xloggc:(.+)$', since = 9, level = 'warn', message = GC_LOG, replace = '-Xlog:gc*:file=%1' },
  {
    pattern = '^%-XX:MaxPermSize=',
    since = 8,
    level = 'warn',
    message = '%s does nothing on Java %d, which has no permanent generation.',
  },
  {
    pattern = '^%-XX:PermSize=',
    since = 8,
    level = 'warn',
    message = '%s does nothing on Java %d, which has no permanent generation.',
  },
  {
    pattern = '^%-XX:[+-]ZGenerational$',
    since = 24,
    level = 'warn',
    message = '%s is obsolete since Java 24, where ZGC is always generational. Java %d ignores it.',
  },
}

---@class java-tools.jvm.Finding
---@field option string
---@field level 'error'|'warn'
---@field message string
---@field replace? string

---Joins words back into a VM options string, quoting the ones with spaces.
---@param words string[]
---@return string
function M.join(words)
  return table.concat(
    vim.tbl_map(function(w)
      return w:find('[%s"\']') and ('"' .. w:gsub('"', '\\"') .. '"') or w
    end, words),
    ' '
  )
end

---The stale flags in `vm_options` on a Java version.
---@param vm_options string|nil
---@param major integer
---@return java-tools.jvm.Finding[]
function M.lint(vm_options, major)
  local out = {}

  for _, option in ipairs(configs.words(vm_options)) do
    for _, flag in ipairs(M.FLAGS) do
      if major >= flag.since and option:find(flag.pattern) then
        table.insert(out, {
          option = option,
          level = flag.level,
          message = flag.message:format(option, major),
          replace = flag.replace and option:gsub(flag.pattern, flag.replace) or nil,
        })
      end
    end
  end

  return out
end

---VM options with the findings fixed: replaced where there is a replacement and `remove` is
---false, dropped otherwise. An option that is already there is not added twice, and the bare
---`-Xlog:gc*` goes when a `-Xlog:gc*:file=` replaced the old log file flag.
---@param vm_options string|nil
---@param findings java-tools.jvm.Finding[]
---@param remove boolean
---@return string
function M.fix(vm_options, findings, remove)
  local by_option = {}

  for _, f in ipairs(findings) do
    by_option[f.option] = f
  end

  local out, seen = {}, {}

  for _, option in ipairs(configs.words(vm_options)) do
    local found = by_option[option]
    local new = found and (not remove and found.replace) or (not found and option) or nil

    if new and not seen[new] then
      seen[new] = true
      table.insert(out, new)
    end
  end

  if seen['-Xlog:gc*'] and vim.iter(out):any(function(o)
    return vim.startswith(o, '-Xlog:gc*:')
  end) then
    out = vim.tbl_filter(function(o)
      return o ~= '-Xlog:gc*'
    end, out)
  end

  return M.join(out)
end

return M
