---@mod java-tools.tools.jpa.console.nplus1 finding N+1 selects in a SQL log
---
---@brief [[
---Reads the log of an app that runs with Hibernate SQL logging, groups the statements by
---request (a request starts at the DispatcherServlet line of its thread) and flags a select
---that repeats within one request and differs only by the id it looks up: the N+1 pattern.
---A finding names the entity of the table and, when the app logged something just before
---the repeats, the class that logged it, which is where the loop is.
---
---The log format is the one `sqllog` asks for: `time [thread] LEVEL logger : message`.
---@brief ]]

local M = {}

---Selects that repeat this often in one request are flagged.
M.THRESHOLD = 3

-- Loggers whose lines say nothing about where the application's own code is.
local FRAMEWORK = { 'org%.', 'com%.zaxxer', 'jakarta%.', 'java%.', 'jdk%.', 'ch%.qos', 'io%.netty', 'liquibase%.' }

local REQUEST = '^(%u+) "([^"]*)"'

---@class java-tools.jpa.LogLine
---@field thread string
---@field logger string
---@field message string

---@class java-tools.jpa.Finding
---@field sql string The statement with its values replaced.
---@field count integer
---@field column? string The column the id is matched on.
---@field entity? string
---@field place? string Class that logged just before the repeats.

---@class java-tools.jpa.Request
---@field label string `GET /shelves`, or the thread of work outside a request.
---@field thread string
---@field statements { sql: string, place?: string }[]
---@field findings java-tools.jpa.Finding[]

---@param text string
---@return java-tools.jpa.LogLine|nil
function M.parse(text)
  local thread, logger, message = text:gsub('\27%[[%d;]*m', ''):match('^%S+ %[(.-)%] %u+%s+(%S+)%s*: (.*)$')

  if thread then
    return { thread = thread, logger = logger, message = message }
  end
end

---A statement with its literals and id lists made alike, so repeats compare equal.
---@param sql string
---@return string
function M.normalize(sql)
  local out = sql:lower():gsub('%s+', ' '):gsub("'[^']*'", '?'):gsub('%f[%w_]%d+%f[^%w_]', '?')

  out = out:gsub('%s*=%s*', ' = '):gsub(' in %b()', ' in (?)')

  return vim.trim(out)
end

---The column a select compares to a value by id, like `shelf_id`, or nil.
---@param sql string normalised
---@return string|nil
local function id_column(sql)
  local where = sql:match(' where (.*)$')

  for column in (where or ''):gmatch('([%w_]+) = %?') do
    if column == 'id' or column:match('_id$') then
      return column
    end
  end

  for column in (where or ''):gmatch('([%w_]+) in %(%?%)') do
    if column == 'id' or column:match('_id$') then
      return column
    end
  end
end

---@param logger string
---@return boolean
local function is_app(logger)
  for _, prefix in ipairs(FRAMEWORK) do
    if logger:find('^' .. prefix) then
      return false
    end
  end

  return true
end

---Entity of a table name, from the model.
---@param model java-tools.index.Model|nil
---@param sql string normalised
---@return string|nil
local function entity_of(model, sql)
  local table_name = sql:match(' from ([%w_]+)')

  for _, e in pairs(model and model.entities or {}) do
    if table_name and (e.table or ''):lower() == table_name then
      return e.class
    end
  end
end

---@param request java-tools.jpa.Request
---@param model java-tools.index.Model|nil
local function flag(request, model)
  local seen, order = {}, {}

  for _, s in ipairs(request.statements) do
    local norm = M.normalize(s.sql)
    local entry = seen[norm]

    if not entry then
      entry = { sql = norm, count = 0 }
      seen[norm] = entry
      order[#order + 1] = entry
    end

    entry.count = entry.count + 1
    entry.place = entry.place or (entry.count == 2 and s.place or nil)
  end

  for _, e in ipairs(order) do
    local column = e.sql:match('^select ') and e.count >= M.THRESHOLD and id_column(e.sql)

    if column then
      request.findings[#request.findings + 1] = {
        sql = e.sql,
        count = e.count,
        column = column,
        entity = entity_of(model, e.sql),
        place = e.place,
      }
    end
  end
end

---Groups the statements of a log by request and flags the N+1 selects.
---@param lines string[]
---@param model? java-tools.index.Model Names the entity of a table.
---@return java-tools.jpa.Request[]
function M.analyze(lines, model)
  local requests = {}
  local open = {} ---@type table<string, java-tools.jpa.Request>
  local last_app = {} ---@type table<string, string>

  for _, text in ipairs(lines) do
    local line = M.parse(text)

    if line then
      local verb, path = line.message:match(REQUEST)

      if verb and line.logger:find('DispatcherServlet', 1, true) then
        open[line.thread] = { label = verb .. ' ' .. path, thread = line.thread, statements = {}, findings = {} }
        requests[#requests + 1] = open[line.thread]
      elseif line.logger:find('DispatcherServlet', 1, true) and line.message:find('^Completed') then
        open[line.thread] = nil
      elseif line.logger == 'org.hibernate.SQL' then
        local request = open[line.thread]

        if not request then
          request = {
            label = 'outside a request, ' .. line.thread,
            thread = line.thread,
            statements = {},
            findings = {},
          }
          open[line.thread] = request
          requests[#requests + 1] = request
        end

        table.insert(request.statements, { sql = line.message, place = last_app[line.thread] })
      elseif is_app(line.logger) then
        last_app[line.thread] = line.logger
      end
    end
  end

  for _, r in ipairs(requests) do
    flag(r, model)
  end

  return requests
end

return M
