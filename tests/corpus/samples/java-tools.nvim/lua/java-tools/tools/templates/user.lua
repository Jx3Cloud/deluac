---@mod java-tools.tools.templates.user your own templates
---
---@brief [[
---Put JSON files in `stdpath('config')/java-tools/templates/`, in the format VS Code
---uses for snippets:
---
--->json
---  {
---    "Rest controller field": {
---      "prefix": "svc",
---      "body": ["private final ${1:Service} ${2:service};"],
---      "description": "A final service field",
---      "context": "class"
---    }
---  }
---<
---
---`prefix` can be a list. `context` is `statement`, `class` or `any` (the default).
---Files are read again when they change.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---@class java-tools.templates.User
---@field prefix string
---@field body string
---@field desc string
---@field where 'statement'|'class'|'any'

local cache = { stamp = nil, list = {} } ---@type { stamp: string|nil, list: java-tools.templates.User[] }

---@return string
function M.dir()
  return vim.fs.joinpath(vim.fn.stdpath('config') --[[@as string]], 'java-tools', 'templates')
end

---@param files string[]
---@return string
local function stamp_of(files)
  local parts = {}

  for _, f in ipairs(files) do
    table.insert(parts, f .. '@' .. tostring(util.mtime(f)))
  end

  return table.concat(parts, '|')
end

---Every user template, read from disk only when a file changed.
---@return java-tools.templates.User[]
function M.list()
  local dir = M.dir()

  if not util.is_dir(dir) then
    return {}
  end

  local files = vim.fn.glob(vim.fs.joinpath(dir, '*.json'), true, true)
  local stamp = stamp_of(files)

  if cache.stamp == stamp then
    return cache.list
  end

  local list = {}

  for _, file in ipairs(files) do
    local data = util.json(util.read_file(file))

    if type(data) ~= 'table' then
      util.warn('Template file is not valid JSON: ' .. vim.fn.fnamemodify(file, ':~'))
    else
      for name, t in pairs(data) do
        local body = type(t.body) == 'table' and table.concat(t.body, '\n') or t.body
        local prefixes = type(t.prefix) == 'table' and t.prefix or { t.prefix }
        local where = (t.context == 'statement' or t.context == 'class') and t.context or 'any'

        for _, prefix in ipairs(prefixes) do
          if type(prefix) == 'string' and type(body) == 'string' then
            table.insert(list, { prefix = prefix, body = body, desc = t.description or name, where = where })
          end
        end
      end
    end
  end

  table.sort(list, function(a, b)
    return a.prefix < b.prefix
  end)

  cache = { stamp = stamp, list = list }

  return list
end

---Opens a template file, writing an example first when there is none.
function M.edit()
  local dir = M.dir()
  local file = vim.fs.joinpath(dir, 'java.json')

  if not util.exists(file) then
    util.write_file(
      file,
      vim.json.encode {
        ['Final service field'] = {
          prefix = 'svc',
          body = { 'private final ${1:Service} ${2:service};' },
          description = 'A final field for constructor injection',
          context = 'class',
        },
      }
    )
  end

  vim.cmd.edit(vim.fn.fnameescape(file))
end

return M
