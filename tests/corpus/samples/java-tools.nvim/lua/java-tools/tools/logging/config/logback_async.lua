---@mod java-tools.tools.logging.config.logback_async sync and async Logback configs
---
---@brief [[
---Turns a Logback config asynchronous and back, as line edits that leave the author's
---formatting and comments alone.
---
---`make_async` puts an `AsyncAppender` beside every appender that `<root>` or a `<logger>`
---uses and points those references at it, so the appender keeps its name and anything
---else that refers to it keeps working. One wrapper serves every logger that uses the
---appender. `make_sync` removes the wrappers and points the references back at the
---appenders inside them. Both give the text back unchanged when there is nothing to do,
---and `make_sync(make_async(text))` is `text`.
---
---A wrapper keeps WARN and ERROR the longest: Logback drops TRACE, DEBUG and INFO first,
---once fewer than `discardingThreshold` places are free in the queue.
---@brief ]]

local M = {}

M.CLASS = 'ch.qos.logback.classic.AsyncAppender'

local QUEUE_SIZE = 8192
local DISCARDING_THRESHOLD = 1024

---@class java-tools.logging.Appender
---@field name string
---@field class string
---@field first integer Line of `<appender`.
---@field last integer Line of `</appender>`.

---The text of the tag that opens on line `i`, up to its `>`.
---@param lines string[]
---@param i integer
---@return string
local function tag(lines, i)
  local parts = {}

  for j = i, math.min(i + 6, #lines) do
    parts[#parts + 1] = lines[j]

    if lines[j]:find('>', 1, true) then
      break
    end
  end

  return table.concat(parts, ' ')
end

---The appenders a config defines.
---@param lines string[]
---@return java-tools.logging.Appender[]
local function appenders(lines)
  local out = {}

  for i, line in ipairs(lines) do
    if line:find('<appender%s') then
      local head = tag(lines, i)
      local last = i

      while lines[last] and not lines[last]:find('</appender>', 1, true) do
        last = last + 1
      end

      out[#out + 1] = {
        name = head:match('name="([^"]+)"'),
        class = head:match('class="([^"]+)"'),
        first = i,
        last = math.min(last, #lines),
      }
    end
  end

  return out
end

---The lines that belong to `<root>` and `<logger>` elements, with the name of the
---`springProfile` they are in.
---@param lines string[]
---@return table<integer, string|boolean> by line, `true` outside any profile
local function scopes(lines)
  local out, open, profile = {}, nil, nil

  for i, line in ipairs(lines) do
    profile = line:match('<springProfile[^>]-name="([^"]+)"') or profile

    if line:find('</springProfile>', 1, true) then
      profile = nil
    end

    local opens = line:match('<root[%s>]') or line:match('<logger[%s>]')

    if opens and not line:find('/>%s*$') then
      open = true
    end

    if open or opens then
      out[i] = profile or true
    end

    if line:find('</root>', 1, true) or line:find('</logger>', 1, true) then
      open = nil
    end
  end

  return out
end

---Whether a scope is the one asked for: any, or a profile whose name has `profile` in it.
---@param scope string|boolean|nil
---@param profile string|nil
---@return boolean
local function in_scope(scope, profile)
  return scope ~= nil and (profile == nil or type(scope) == 'string' and scope:find(profile, 1, true) ~= nil)
end

---@param name string
---@param taken table<string, boolean>
---@return string
local function async_name(name, taken)
  local candidate, n = 'ASYNC_' .. name, 1

  while taken[candidate] do
    n = n + 1
    candidate = ('ASYNC_%s_%d'):format(name, n)
  end

  return candidate
end

---The lines of the wrapper of appender `a`, indented like it.
---@param lines string[]
---@param a java-tools.logging.Appender
---@param wrapper string
---@return string[]
local function block(lines, a, wrapper)
  local indent = lines[a.first]:match('^(%s*)')
  local unit = (lines[a.first + 1] or ''):match('^(%s*)'):sub(#indent + 1)
  local inner = indent .. (unit ~= '' and unit or '    ')

  return {
    ('%s<appender name="%s" class="%s">'):format(indent, wrapper, M.CLASS),
    ('%s<appender-ref ref="%s"/>'):format(inner, a.name),
    ('%s<queueSize>%d</queueSize>'):format(inner, QUEUE_SIZE),
    ('%s<discardingThreshold>%d</discardingThreshold>'):format(inner, DISCARDING_THRESHOLD),
    inner .. '<neverBlock>true</neverBlock>',
    inner .. '<includeCallerData>false</includeCallerData>',
    indent .. '</appender>',
  }
end

---The config with an asynchronous wrapper around every appender the loggers use.
---@param text string
---@param opts? { profile?: string } Only references inside the `springProfile` that has this in its name.
---@return string text, integer count Wrappers added.
function M.make_async(text, opts)
  local profile = opts and opts.profile
  local lines = vim.split(text, '\n', { plain = true })
  local scope = scopes(lines)
  local defined, taken = {}, {}

  for _, a in ipairs(appenders(lines)) do
    defined[a.name] = a
    taken[a.name] = true
  end

  local wrap = {} ---@type table<string, string>
  local order = {} ---@type java-tools.logging.Appender[]

  for i, line in ipairs(lines) do
    local ref = in_scope(scope[i], profile) and line:match('<appender%-ref%s+ref="([^"]+)"')
    local a = ref and defined[ref]

    if a and a.class and not a.class:find('Async', 1, true) then
      if not wrap[ref] then
        wrap[ref] = async_name(ref, taken)
        taken[wrap[ref]] = true
        order[#order + 1] = a
      end

      lines[i] = line:gsub('ref="' .. vim.pesc(ref) .. '"', 'ref="' .. wrap[ref] .. '"', 1)
    end
  end

  table.sort(order, function(x, y)
    return x.last > y.last
  end)

  for _, a in ipairs(order) do
    local rows = block(lines, a, wrap[a.name])

    table.insert(rows, 1, '')

    for k, row in ipairs(rows) do
      table.insert(lines, a.last + k, row)
    end
  end

  return table.concat(lines, '\n'), #order
end

---The appender an `AsyncAppender` wraps, when it wraps exactly one.
---@param lines string[]
---@param a java-tools.logging.Appender
---@return string|nil
local function wrapped(lines, a)
  local refs = {}

  for i = a.first, a.last do
    refs[#refs + 1] = lines[i]:match('<appender%-ref%s+ref="([^"]+)"')
  end

  return #refs == 1 and refs[1] or nil
end

---The config with every asynchronous wrapper taken out and the references pointed back
---at the appender inside it.
---@param text string
---@return string text, integer count Wrappers removed.
function M.make_sync(text)
  local lines = vim.split(text, '\n', { plain = true })
  local scope = scopes(lines)
  local all = appenders(lines)
  local defined, used = {}, {}

  for _, a in ipairs(all) do
    defined[a.name] = true
  end

  for i, line in ipairs(lines) do
    used[scope[i] and line:match('<appender%-ref%s+ref="([^"]+)"') or ''] = true
  end

  local gone = {}

  for _, a in ipairs(all) do
    local target = a.class == M.CLASS and used[a.name] and wrapped(lines, a)

    if target and defined[target] then
      for i, line in ipairs(lines) do
        if scope[i] then
          lines[i] = line:gsub('ref="' .. vim.pesc(a.name) .. '"', 'ref="' .. target .. '"')
        end
      end

      gone[#gone + 1] = a
    end
  end

  table.sort(gone, function(x, y)
    return x.first > y.first
  end)

  for _, a in ipairs(gone) do
    local from = (lines[a.first - 1] or ''):find('%S') and a.first or a.first - 1

    for _ = from, a.last do
      table.remove(lines, from)
    end
  end

  return table.concat(lines, '\n'), #gone
end

---Whether every appender the loggers use is an asynchronous one, and at least one is.
---@param text string
---@return boolean
function M.is_async(text)
  local lines = vim.split(text, '\n', { plain = true })
  local scope = scopes(lines)
  local async = {}

  for _, a in ipairs(appenders(lines)) do
    async[a.name] = a.class ~= nil and a.class:find('Async', 1, true) ~= nil
  end

  local seen = false

  for i, line in ipairs(lines) do
    local ref = scope[i] and line:match('<appender%-ref%s+ref="([^"]+)"')

    if ref and async[ref] ~= nil then
      seen = true

      if not async[ref] then
        return false
      end
    end
  end

  return seen
end

return M
