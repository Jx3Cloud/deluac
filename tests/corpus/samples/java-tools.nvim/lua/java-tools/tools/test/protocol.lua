---@mod java-tools.tools.test.protocol test runner protocol
---
---@brief [[
---Parses the line protocol of the Eclipse RemoteTestRunner, which the JUnit and
---TestNG runners of vscode-java-test speak over a socket:
---
---  %TESTC  <count> v2
---  %TSTTREE<id>,<name>,<isSuite>,<count>,<isDynamic>,<parentId>,<displayName>,<params>,<uniqueId>
---  %TESTS  <id>,<name>       test started
---  %TESTE  <id>,<name>       test ended
---  %FAILED <id>,<name>       assertion failed
---  %ERROR  <id>,<name>       error
---  %TRACES ... %TRACEE       stack trace of the last failure
---  %EXPECTS ... %EXPECTE     expected value
---  %ACTUALS ... %ACTUALE     actual value
---  %RUNTIME<ms>              total time
---
---Names look like `method(com.acme.FooTest)` or `com.acme.FooTest`.
---@brief ]]

local M = {}

---@class java-tools.test.Result
---@field id string
---@field name string Raw runner name.
---@field class string Fully qualified class.
---@field method string|nil
---@field display string|nil
---@field status 'running'|'passed'|'failed'|'skipped'
---@field started number|nil hrtime
---@field duration number|nil ms
---@field message string|nil First line of the failure.
---@field trace string[]
---@field expected string|nil
---@field actual string|nil
---@field suite boolean

---Splits on commas that are not escaped with a backslash, and unescapes.
---@param s string
---@return string[]
function M.split(s)
  local parts = {}
  local cur = {}
  local i = 1

  while i <= #s do
    local ch = s:sub(i, i)

    if ch == '\\' and i < #s then
      table.insert(cur, s:sub(i + 1, i + 1))
      i = i + 2
    elseif ch == ',' then
      table.insert(parts, table.concat(cur))
      cur = {}
      i = i + 1
    else
      table.insert(cur, ch)
      i = i + 1
    end
  end

  table.insert(parts, table.concat(cur))

  return parts
end

---Class and method of a runner name.
---@param name string
---@return string class, string|nil method, string|nil prefix
function M.parse_name(name)
  local prefix

  for _, p in ipairs { '@AssumptionFailure: ', '@Ignore: ' } do
    if vim.startswith(name, p) then
      prefix = p
      name = name:sub(#p + 1)
    end
  end

  -- The class is inside the last pair of parentheses: `method(params)(com.Foo)` happens for
  -- parameterized tests, so match the last one.
  local method, class = name:match('^(.-)%(([^()]*)%)[^(]*$')

  if method and class and class ~= '' and method ~= '' then
    return class, method, prefix
  end

  return name, nil, prefix
end

---The longest line kept while waiting for its newline, in bytes.
M.MAX_LINE = 1024 * 1024

---@class java-tools.test.Parser
---@field results table<string, java-tools.test.Result>
---@field order string[] Ids in the order they started.
---@field total integer|nil
---@field runtime number|nil
---@field on_event fun(kind: string, result: java-tools.test.Result|nil)
---@field private buf string
---@field private mode string|nil
---@field private last string|nil id of the last failure

---@param on_event? fun(kind: string, result: java-tools.test.Result|nil)
---@return java-tools.test.Parser
function M.new(on_event)
  local self = {
    results = {},
    order = {},
    buf = '',
    on_event = on_event or function() end,
  }

  return setmetatable(self, { __index = M })
end

---@param self java-tools.test.Parser
---@param id string
---@param name string
---@return java-tools.test.Result
local function get(self, id, name)
  local r = self.results[id]

  if not r then
    local class, method = M.parse_name(name)
    r = { id = id, name = name, class = class, method = method, status = 'running', trace = {}, suite = false }
    self.results[id] = r
  end

  return r
end

---@param self java-tools.test.Parser
---@param rest string
---@return string id, string name
local function id_name(rest)
  rest = vim.trim(rest)
  local comma = rest:find(',', 1, true)

  if not comma then
    return rest, rest
  end

  return rest:sub(1, comma - 1), rest:sub(comma + 1):gsub('\\,', ',')
end

---Handles one line.
---@param line string
function M:line(line)
  line = line:gsub('\r$', '')

  if self.mode == 'trace' then
    if vim.startswith(line, '%TRACEE') then
      self.mode = nil
    elseif self.last then
      table.insert(self.results[self.last].trace, line)
    end

    return
  elseif self.mode == 'expected' or self.mode == 'actual' then
    local endtag = self.mode == 'expected' and '%EXPECTE' or '%ACTUALE'

    if vim.startswith(line, endtag) then
      self.mode = nil
    elseif self.last then
      local r = self.results[self.last]
      r[self.mode] = r[self.mode] and (r[self.mode] .. '\n' .. line) or line
    end

    return
  end

  if vim.startswith(line, '%TESTC') then
    self.total = tonumber(line:match('%%TESTC%s+(%d+)'))
  elseif vim.startswith(line, '%TSTTREE') then
    local parts = M.split(line:sub(#'%TSTTREE' + 1))
    local r = get(self, parts[1], parts[2] or '')
    r.suite = parts[3] == 'true'
    r.display = parts[7] ~= '' and parts[7] or nil
    self.on_event('tree', r)
  elseif vim.startswith(line, '%TESTS') then
    local id, name = id_name(line:sub(7))
    local r = get(self, id, name)
    local _, _, prefix = M.parse_name(name)
    r.status = prefix == '@Ignore: ' and 'skipped' or 'running'
    r.started = vim.uv.hrtime()
    table.insert(self.order, id)
    self.on_event('start', r)
  elseif vim.startswith(line, '%TESTE') then
    local id, name = id_name(line:sub(7))
    local r = get(self, id, name)

    if r.status == 'running' then
      r.status = 'passed'
    end

    if r.started then
      r.duration = (vim.uv.hrtime() - r.started) / 1e6
    end

    self.on_event('end', r)
  elseif vim.startswith(line, '%FAILED') or vim.startswith(line, '%ERROR') then
    local id, name = id_name(line:sub(8))
    local r = get(self, id, name)
    local _, _, prefix = M.parse_name(name)
    r.status = prefix == '@AssumptionFailure: ' and 'skipped' or 'failed'
    self.last = id
    self.on_event('fail', r)
  elseif vim.startswith(line, '%TRACES') then
    self.mode = 'trace'
  elseif vim.startswith(line, '%EXPECTS') then
    self.mode = 'expected'
  elseif vim.startswith(line, '%ACTUALS') then
    self.mode = 'actual'
  elseif vim.startswith(line, '%RUNTIME') then
    self.runtime = tonumber(line:match('%%RUNTIME(%d+)'))
    self:finish_traces()
    self.on_event('done', nil)
  end
end

---Feeds raw socket data.
---@param chunk string
function M:feed(chunk)
  self.buf = self.buf .. chunk

  -- A line that never ends is not the runner talking, so the buffer is not allowed to grow.
  if #self.buf > M.MAX_LINE and not self.buf:find('\n', 1, true) then
    self.buf = ''
    return
  end

  while true do
    local nl = self.buf:find('\n', 1, true)

    if not nl then
      break
    end

    local line = self.buf:sub(1, nl - 1)
    self.buf = self.buf:sub(nl + 1)
    self:line(line)
  end
end

---Fills in each failure's message from its trace.
function M:finish_traces()
  for _, r in pairs(self.results) do
    if r.status == 'failed' and not r.message and #r.trace > 0 then
      r.message = vim.trim(r.trace[1])
    end
  end
end

---Ends the stream, flushing a last line without a newline.
function M:close()
  if self.buf ~= '' then
    self:line(self.buf)
    self.buf = ''
  end

  self:finish_traces()

  for _, r in pairs(self.results) do
    if r.status == 'running' and not r.suite then
      r.status = 'failed'
      r.message = r.message or 'The test did not finish'
    end
  end
end

---Results of real tests (not suites), in run order.
---@return java-tools.test.Result[]
function M:tests()
  local list = {}

  for _, id in ipairs(self.order) do
    local r = self.results[id]

    if r and r.method and not r.suite then
      table.insert(list, r)
    end
  end

  return list
end

---Finds the first stack frame of a trace inside `class`, as `{ class, file, line }`.
---@param trace string[]
---@param class string
---@return { class: string, file: string, line: integer }|nil
function M.frame_in(trace, class)
  for _, line in ipairs(trace) do
    local cls, file, lnum = line:match('at%s+([%w_.$]+)%.[%w_$<>]+%(([%w_$]+%.java):(%d+)%)')

    if cls and (cls == class or vim.startswith(cls, class .. '$')) then
      return {
        class = cls,
        file = file,
        line = tonumber(lnum) --[[@as integer]],
      }
    end
  end
end

---Every stack frame of a trace, as `{ class, file, line, text }`.
---@param trace string[]
---@return { class: string, file: string, line: integer, text: string }[]
function M.frames(trace)
  local list = {}

  for _, line in ipairs(trace) do
    local cls, file, lnum = line:match('at%s+([%w_.$]+)%.[%w_$<>]+%(([%w_$]+%.java):(%d+)%)')

    if cls then
      table.insert(list, { class = cls, file = file, line = tonumber(lnum), text = vim.trim(line) })
    end
  end

  return list
end

return M
