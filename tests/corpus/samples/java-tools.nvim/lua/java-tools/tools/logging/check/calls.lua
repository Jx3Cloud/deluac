---@mod java-tools.tools.logging.check.calls the SLF4J calls of a file
---
---@brief [[
---Finds what the checks look at, once per file: the logger variables, the log calls on
---them with their arguments, and the catch blocks with their parameter. A name is a logger
---when it is declared with the type `Logger`, or is `log` in a file that uses Lombok's
---`@Slf4j`. Everything is read from the tokens the server already made.
---@brief ]]

local M = {}

local LEVELS = { trace = true, debug = true, info = true, warn = true, error = true }

---Names that are loggers in the file.
---@param f java-tools.concurrency.File
---@return table<string, boolean>
local function loggers(f)
  local out = {}

  for k, t in ipairs(f.toks) do
    local name = t.t == 'ident' and t.v == 'Logger' and f:name(k + 1)

    if name and (f:is(k + 2, '=') or f:is(k + 2, ';') or f:is(k + 2, ',') or f:is(k + 2, ')')) then
      out[name] = true
    end
  end

  if f.text:find('@Slf4j', 1, true) then
    out.log = true
  end

  return out
end

---Whether tokens `a` to `b` have no comment in them, so a rewrite of them loses none. A `//` inside a
---string counts as a comment, which only means no fix is offered. One search of the text, where
---walking the tokens would allocate for each.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@return boolean
function M.plain(f, a, b)
  return not f.text:sub(f.toks[a].s, f.toks[b].e):find('/[/*]')
end

---The catch blocks of the file.
---@param f java-tools.concurrency.File
---@return { name: string, open: integer, close: integer }[] token of `{` and `}` of the block
function M.catches(f)
  if f.catch_list then
    return f.catch_list
  end

  local out = {}

  for k, t in ipairs(f.toks) do
    if t.t == 'ident' and t.v == 'catch' and f:is(k + 1, '(') then
      local close = f:pair(k + 1)
      local name = close and f:name(close - 1)
      local block = close and f:is(close + 1, '{') and f:pair(close + 1)

      if name and block then
        out[#out + 1] = { name = name, open = close + 1, close = block }
      end
    end
  end

  f.catch_list = out

  return out
end

---The catch parameter `name` is in token `k`, when it is one.
---@param f java-tools.concurrency.File
---@param name string
---@param k integer
---@return boolean
function M.is_caught(f, name, k)
  for _, c in ipairs(M.catches(f)) do
    if c.name == name and k > c.open and k < c.close then
      return true
    end
  end

  return false
end

---Whether tokens `a` to `b` are an exception: a catch parameter, a variable declared with an exception
---type, or a `new` exception.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@return boolean
function M.is_throwable(f, a, b)
  local name = f:name(a)

  if a == b and name then
    local ty = f:type_before(name, a) or ''

    return M.is_caught(f, name, a) or ty == 'Throwable' or ty:match('Exception$') ~= nil or ty:match('Error$') ~= nil
  end

  return f:is(a, 'new') and (f:name(a + 1) or ''):match('Exception$') ~= nil
end

---Every log call of the file.
---@param f java-tools.concurrency.File
---@return { level: string, name: integer, k: integer, open: integer, close: integer, args: table[] }[]
function M.of(f)
  if f.log_calls then
    return f.log_calls
  end

  local out, names = {}, loggers(f)

  if next(names) == nil then
    f.log_calls = out

    return out
  end

  for k, t in ipairs(f.toks) do
    if t.t == 'ident' and LEVELS[t.v] and f:is(k - 1, '.') and f:is(k + 1, '(') and names[f:name(k - 2) or ''] then
      local close = f:pair(k + 1)

      local qualified = f:is(k - 3, '.') and not f:is(k - 4, 'this')

      if close and not qualified then
        out[#out + 1] = { level = t.v, name = k - 2, k = k, open = k + 1, close = close, args = f:args(k + 1) }
      end
    end
  end

  f.log_calls = out

  return out
end

---Index of the message argument: the first, or the second after a marker.
---@param f java-tools.concurrency.File
---@param call table
---@return integer
function M.message_index(f, call)
  local first, second = call.args[1], call.args[2]

  if first and second and first[1] == first[2] and f:name(first[1]) and f.toks[second[1]].t == 'string' then
    return 2
  end

  return 1
end

---The number of `{}` placeholders of a message, `\{}` not counted.
---@param raw string
---@return integer
function M.placeholders(raw)
  local n = 0

  for before in raw:gmatch('(.?){}') do
    n = n + (before == '\\' and 0 or 1)
  end

  return n
end

return M
