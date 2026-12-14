---@mod java-tools.tools.logging.mdc the MDC keys of a project
---
---@brief [[
---Finds the keys a project puts in the MDC: `MDC.put("key", ...)` and `MDC.get("key")` in its
---sources, `ThreadContext` the same for Log4j2, and `%X{key}` in its logging configs. The log
---patterns the tool generates carry them, and completion offers them inside `%X{...}` and
---`MDC.get("...")`.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---The key a request filter puts in the MDC when nothing else says.
M.DEFAULT = 'requestId'

local CALLS = { 'MDC%.put', 'MDC%.get', 'MDC%.remove', 'MDC%.putCloseable', 'ThreadContext%.put', 'ThreadContext%.get' }

---The keys written in a Java source.
---@param text string
---@param seen table<string, boolean>
local function from_java(text, seen)
  for _, call in ipairs(CALLS) do
    for key in text:gmatch(call .. '%s*%(%s*"([^"]+)"') do
      seen[key] = true
    end
  end
end

---The keys of a Java source, sorted.
---@param text string
---@return string[]
function M.in_text(text)
  local seen = {}

  from_java(text, seen)

  local list = vim.tbl_keys(seen)

  table.sort(list)

  return list
end

---The keys of the files of a project, sorted. Kept until the files could have changed.
---@param root string
---@return string[]
function M.keys(root)
  return require('java-tools.core.watch').memo(root, 'logging.mdc', function()
    local seen = {}
    local project = require('java-tools.core.project')

    for _, dir in ipairs(project.source_dirs(root, 'main')) do
      for _, path in ipairs(util.find_files(dir, '%.java$')) do
        from_java(util.read_file(path) or '', seen)
      end
    end

    for _, dir in ipairs(project.source_dirs(root, 'resources')) do
      for _, path in ipairs(util.glob(dir, '*.xml')) do
        for key in (util.read_file(path) or ''):gmatch('%%X{([%w_.%-]+)') do
          seen[key] = true
        end
      end
    end

    local list = vim.tbl_keys(seen)

    table.sort(list)

    return list, {}
  end)
end

---The keys that go in a generated log pattern: the request id first, then the keys of the project.
---@param root string
---@return string[]
function M.pattern_keys(root)
  local list = { M.DEFAULT }

  for _, key in ipairs(M.keys(root)) do
    if key ~= M.DEFAULT and not key:match('^trace') and not key:match('^span') then
      list[#list + 1] = key
    end
  end

  return list
end

return M
