---@mod java-tools.tools.test.compare expected and actual side by side
---
---@brief [[
---For a failed assertion, opens expected and actual in a new tab as a vim diff, so a
---long string, a JSON body or a list shows exactly where they differ. `q` closes it.
---
---It reads what the test runner sends, and otherwise the failure message: JUnit
---(`expected: <a> but was: <b>`), opentest4j and AssertJ (`expected: a` / `but was: b`),
---AssertJ's `Expecting actual: ... to be equal to: ...` and Hamcrest.
---@brief ]]

local M = {}

---Removes the stack trace that may follow a value.
---@param s string
---@return string
local function strip_trace(s)
  local cut = s:find('\n%s*at [%w_$.]+%(') or s:find('\n%s*at [%w_$.]+%.[%w_$<>]+%(')
  s = cut and s:sub(1, cut - 1) or s
  return vim.trim(s)
end

---Turns a quoted Java string into its text, so `"a\nb"` diffs as two lines.
---@param s string
---@return string
local function unquote(s)
  local inner = s:match('^"(.*)"$')

  if not inner then
    return s
  end

  return (inner:gsub('\\(.)', { n = '\n', t = '\t', r = '', ['"'] = '"', ['\\'] = '\\' }))
end

---Indents JSON so objects diff key by key. Leaves anything else alone.
---@param s string
---@return string
local function pretty_json(s)
  if not s:match('^%s*[{%[]') then
    return s
  end

  local ok, decoded = pcall(vim.json.decode, s)

  if not ok or type(decoded) ~= 'table' then
    return s
  end

  local out = {}

  local function emit(v, indent)
    local pad = string.rep('  ', indent)

    if type(v) ~= 'table' then
      return vim.json.encode(v)
    end

    local is_list = vim.islist(v)
    local keys = {}

    for k in pairs(v) do
      table.insert(keys, k)
    end

    if not is_list then
      table.sort(keys)
    end

    if #keys == 0 then
      return is_list and '[]' or '{}'
    end

    local parts = {}

    for i, k in ipairs(keys) do
      local key = is_list and i or k
      local value = emit(v[key], indent + 1)
      table.insert(parts, pad .. '  ' .. (is_list and '' or (vim.json.encode(k) .. ': ')) .. value)
    end

    return (is_list and '[' or '{') .. '\n' .. table.concat(parts, ',\n') .. '\n' .. pad .. (is_list and ']' or '}')
  end

  table.insert(out, emit(decoded, 0))

  return table.concat(out)
end

local PATTERNS = {
  -- JUnit 4 and 5 assertEquals.
  { 'expected: <(.-)> but was: <(.*)>', 'expected_first' },
  -- AssertJ isEqualTo: actual first, then expected, then a closing remark.
  { 'Expecting actual:%s*\n(.-)\n%s*to be equal to:%s*\n(.-)\n%s*but was not', 'actual_first' },
  { 'Expecting actual:%s*\n(.-)\n%s*to be equal to:%s*\n(.*)', 'actual_first' },
  -- opentest4j and AssertJ's newer format.
  { '[Ee]xpected:%s*(.-)%s*\n%s*but was:%s*(.*)', 'expected_first' },
  { '[Ee]xpected:%s*(.-)%s*\n%s*[Aa]ctual:%s*(.*)', 'expected_first' },
  -- Hamcrest.
  { 'Expected:%s*(.-)%s*\n%s*but:%s*was%s*(.*)', 'expected_first' },
}

---Expected and actual of a failure, or nil when the message has neither.
---@param r { expected?: string, actual?: string, message?: string, trace?: string[] }
---@return string|nil expected, string|nil actual
function M.values(r)
  if r.expected or r.actual then
    return r.expected or '', r.actual or ''
  end

  local text = table.concat({ r.message or '', table.concat(r.trace or {}, '\n') }, '\n')

  for _, p in ipairs(PATTERNS) do
    local a, b = text:match(p[1])

    if a then
      a, b = strip_trace(a), strip_trace(b)

      if p[2] == 'actual_first' then
        return b, a
      end

      return a, b
    end
  end
end

---The text to show for a value: unquoted strings and indented JSON.
---@param v string
---@return string[]
function M.lines(v)
  return vim.split(pretty_json(unquote(vim.trim(v))), '\n', { plain = true })
end

---@param name string
---@param lines string[]
---@return integer buf
local function scratch(name, lines)
  local buf = vim.api.nvim_get_current_buf()
  vim.bo[buf].buftype = 'nofile'
  vim.bo[buf].bufhidden = 'wipe'
  vim.bo[buf].swapfile = false
  pcall(vim.api.nvim_buf_set_name, buf, name)
  vim.api.nvim_buf_set_lines(buf, 0, -1, false, lines)
  vim.bo[buf].modifiable = false

  return buf
end

---Opens expected and actual of a failed result in a diff tab.
---@param r java-tools.test.Result
function M.open(r)
  local util = require('java-tools.core.util')
  local expected, actual = M.values(r)

  if not expected then
    util.warn('This failure has no expected and actual values to compare')
    return
  end

  local title = (r.method or r.class or 'test'):gsub('%(.*$', '')

  vim.cmd('tabnew')
  local left = scratch('java-tools://expected/' .. title, M.lines(expected))
  vim.cmd.diffthis()

  vim.cmd('rightbelow vnew')
  local right = scratch('java-tools://actual/' .. title, M.lines(actual))
  vim.cmd.diffthis()

  for _, buf in ipairs { left, right } do
    vim.keymap.set('n', 'q', '<cmd>tabclose<cr>', { buffer = buf, nowait = true, desc = 'Close the comparison' })
  end

  vim.cmd('wincmd h')
end

return M
