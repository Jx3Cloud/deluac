---@mod java-tools.tools.modern.rules.textblock concatenated lines as a text block
---
---@brief [[
---Three or more string literals joined with `+`, each but the last ending in `\n`, become
---a text block (Java 15, JEP 378). The block is indented one level deeper than the
---statement, with the closing quotes on their own line when the last literal ends in
---`\n` and right after the text when it does not.
---
---Escapes are kept where a text block needs them: `\"` turns into a plain quote unless
---that would make three in a row, a space or tab at the end of a line becomes `\s` or
---`\t`, which a text block would otherwise strip, and other escapes stay. Nothing is
---offered when the lines are blank but not empty, or when the closing quotes would share
---a line with the text and every line starts with white space: the block would lose its
---indentation. Literals mixed with variables, or followed by `+`, `.` or another operand
---that binds tighter, are left alone.
---@brief ]]

local code = require('java-tools.tools.modern.code')
local facts = require('java-tools.tools.modern.facts')

local M = {}

---Whether the raw content of a literal ends in a real `\n` escape.
---@param raw string
---@return boolean
local function ends_in_newline(raw)
  local slashes = raw:match('(\\*)n$')

  return slashes ~= nil and #slashes % 2 == 1
end

---Splits raw literal content into the lines of the text block.
---@param raw string
---@param plain_quotes boolean Write `\"` as a plain quote.
---@return string[]
local function split(raw, plain_quotes)
  local lines, cur, i = {}, {}, 1

  while i <= #raw do
    local c = raw:sub(i, i)
    local nxt = raw:sub(i + 1, i + 1)

    if c ~= '\\' then
      cur[#cur + 1] = c
      i = i + 1
    elseif nxt == 'n' then
      lines[#lines + 1] = table.concat(cur)
      cur = {}
      i = i + 2
    else
      cur[#cur + 1] = (nxt == "'" or nxt == '"' and plain_quotes) and nxt or c .. nxt
      i = i + 2
    end
  end

  lines[#lines + 1] = table.concat(cur)

  return lines
end

---The lines of the block and whether its closing quotes go on a line of their own.
---@param raw string
---@return string[]|nil, boolean|nil
local function block_lines(raw)
  local lines = split(raw, true)
  local own = lines[#lines] == ''

  if own then
    lines[#lines] = nil
  end

  if table.concat(lines, '\n'):find('"""', 1, true) or not own and lines[#lines]:find('"$') then
    lines = split(raw, false)

    if own then
      lines[#lines] = nil
    end
  end

  local indented = true

  for k, line in ipairs(lines) do
    if line ~= '' and not line:find('%S') then
      return nil
    end

    indented = indented and (line == '' or line:find('^%s') ~= nil)
    lines[k] = line:gsub('[ \t]$', function(c)
      return c == ' ' and '\\s' or '\\t'
    end)
  end

  if indented and not own then
    return nil
  end

  return lines, own
end

---The string tokens joined by `+` from token `i`, and the last token of the chain.
---@param f java-tools.concurrency.File
---@param i integer
---@return integer[], integer
local function chain(f, i)
  local out, k = { i }, i

  while f:is(k + 1, '+') and f.toks[k + 2] and f.toks[k + 2].t == 'string' do
    k = k + 2
    out[#out + 1] = k
  end

  return out, k
end

---@param f java-tools.concurrency.File
---@param first integer
---@param pieces integer[]
---@return string|nil
local function render(f, first, pieces)
  local raw = {}

  for n, k in ipairs(pieces) do
    if n < #pieces and not ends_in_newline(f.toks[k].v) then
      return nil
    end

    raw[#raw + 1] = f.toks[k].v
  end

  local lines, own = block_lines(table.concat(raw))

  if not lines then
    return nil
  end

  local s = f.toks[first].s
  local indent = code.indent(f, s)
  local row = require('java-tools.java.scanner').rc(f.starts, s)
  local starts_line = not f.text:sub(f.starts[row + 1], s - 1):find('%S')
  local prefix = starts_line and indent or indent .. code.unit(indent)
  local out = {}

  for _, line in ipairs(lines) do
    out[#out + 1] = line == '' and '' or prefix .. line
  end

  local body = table.concat(out, '\n')

  return own and ('"""\n%s\n%s"""'):format(body, prefix) or ('"""\n%s"""'):format(body)
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not facts.supported('text_blocks', f.major, f.preview) then
    return out
  end

  for i, t in ipairs(f.toks) do
    if t.t == 'string' and not f:is(i - 1, '+') then
      local pieces, last = chain(f, i)
      local after = f.toks[last + 1]
      local alone = not (after and (after.v == '+' or after.v == '.') and after.t == 'op')
      local text = #pieces >= 3 and alone and code.clean(f, i, last) and render(f, i, pieces)

      if text then
        out[#out + 1] = code.hint(f, i, last, 'text-block', 'These lines can be a text block', {
          title = 'Convert to a text block',
          edits = { f:replace(i, last, text) },
        })
      end
    end
  end

  return out
end

return M
