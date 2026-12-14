---@mod java-tools.tools.maven.state per project build settings
---
---@brief [[
---Settings the Maven and Gradle tools remember per project root in a JSON file of
---stdpath('state'): offline mode, the history of what ran and tool specific flags.
---@brief ]]

local project = require('java-tools.core.project')
local util = require('java-tools.core.util')

local M = {}

local HISTORY_SIZE = 30

---@class java-tools.build.Store
---@field settings fun(root: string): table
---@field save fun()
---@field current fun(buf?: integer): java-tools.Project|nil
---@field remember fun(s: table, entry: string)
---@field toggle fun(key: string, label: string)

---Settings store kept in `stdpath('state')/<file>`.
---@param file string file name
---@param defaults table settings of a project seen for the first time; list fields are created when missing
---@param build 'maven'|'gradle' build tool the store serves
---@return java-tools.build.Store
function M.new(file, defaults, build)
  local path = vim.fs.joinpath(vim.fn.stdpath('state') --[[@as string]], file)
  local state ---@type table<string, table>
  local store = {}

  local function save()
    pcall(util.write_file, path, vim.json.encode(state or {}))
  end

  store.save = save

  function store.settings(root)
    state = state or util.json(util.read_file(path)) or {}
    state[root] = state[root] or vim.deepcopy(defaults)

    for key, value in pairs(defaults) do
      if type(value) == 'table' and state[root][key] == nil then
        state[root][key] = vim.deepcopy(value)
      end
    end

    return state[root]
  end

  ---The project of the current buffer, or nil with a warning when it uses another build tool.
  function store.current(buf)
    local p = project.of(buf)

    if p.build ~= build then
      util.warn(('Not a %s project: %s'):format(build == 'maven' and 'Maven' or 'Gradle', p.root))
      return nil
    end

    return p
  end

  ---Puts an entry first in the history of a project: no duplicates, at most 30.
  function store.remember(s, entry)
    s.history = vim.tbl_filter(function(h)
      return h ~= entry
    end, s.history)
    table.insert(s.history, 1, entry)
    s.history = vim.list_slice(s.history, 1, HISTORY_SIZE)
    save()
  end

  ---Flips a boolean setting of the current project and tells which way it went.
  function store.toggle(key, label)
    local p = store.current()

    if p then
      local s = store.settings(p.root)
      s[key] = not s[key]
      save()
      util.notify(label .. (s[key] and ' on' or ' off'))
    end
  end

  return store
end

return M
