---@mod java-tools.tools.modern.code token helpers the rules share
---
---@brief [[
---Small questions about the tokens of a file that most rules ask: where a statement ends,
---whether a range holds a comment, how a line is indented, where a type name stops.
---The rules never read the text for these, they walk the tokens the server shares.
---@brief ]]

local scanner = require('java-tools.java.scanner')
local analysis = require('java-tools.tools.concurrency.analysis')

local M = {}

---Statements that end at the first `;` or block, by their first word.
local LOOPS = { ['for'] = true, ['while'] = true, ['synchronized'] = true, ['switch'] = true }

---Words that can follow a `(` without it being a call.
M.KEYWORDS = {
  ['return'] = true,
  ['if'] = true,
  ['while'] = true,
  ['for'] = true,
  ['switch'] = true,
  ['case'] = true,
  ['throw'] = true,
  ['new'] = true,
  ['else'] = true,
  ['yield'] = true,
  ['synchronized'] = true,
}

---The index of the first token at or after the byte offset `pos`.
---@param f java-tools.concurrency.File
---@param pos integer
---@return integer
function M.tok_index(f, pos)
  local lo, hi = 1, #f.toks + 1

  while lo < hi do
    local mid = math.floor((lo + hi) / 2)

    if f.toks[mid].s < pos then
      lo = mid + 1
    else
      hi = mid
    end
  end

  return lo
end

---Whether tokens `a` to `b` have only white space between them, so a rewrite of the range
---loses no comment.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@return boolean
function M.clean(f, a, b)
  for i = a + 1, b do
    if f.text:sub(f.toks[i - 1].e + 1, f.toks[i].s - 1):find('%S') then
      return false
    end
  end

  return true
end

---The values of tokens `a` to `b` joined, to compare two spans of tokens.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@return string
function M.key(f, a, b)
  local out = {}

  for i = a, b do
    out[#out + 1] = f.toks[i].v
  end

  return table.concat(out, ' ')
end

---Leading white space of the line that holds byte offset `pos`.
---@param f java-tools.concurrency.File
---@param pos integer
---@return string
function M.indent(f, pos)
  local row = scanner.rc(f.starts, pos)

  return f.lines[row + 1]:match('^%s*')
end

---One level of indentation, in the style of `indent`.
---@param indent string
---@return string
function M.unit(indent)
  return indent:find('\t', 1, true) and '\t' or '    '
end

---`text` with `extra` added to the start of every line after the first.
---@param text string
---@param extra string
---@return string
function M.reindent(text, extra)
  return (text:gsub('\n([^\n])', '\n' .. extra .. '%1'))
end

---Index of the last token of the type that starts at token `i`: a qualified name, type
---arguments and array brackets.
---@param f java-tools.concurrency.File
---@param i integer
---@return integer|nil
function M.type_end(f, i)
  if not f:name(i) or M.KEYWORDS[f.toks[i].v] then
    return nil
  end

  local k = i

  while f:is(k + 1, '.') and f:name(k + 2) do
    k = k + 2
  end

  if f:is(k + 1, '<') then
    k = f:generic_end(k + 1)

    if not k then
      return nil
    end
  end

  while f:is(k + 1, '[') and f:is(k + 2, ']') do
    k = k + 2
  end

  return k
end

---Whether tokens `a` to `b` are a type without type arguments.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@return boolean
function M.plain_type(f, a, b)
  for i = a, b do
    if f:is(i, '<') then
      return false
    end
  end

  return true
end

---Index of the last token of the statement that starts at token `i`, whole `if` chains,
---loops and `try` statements included.
---@param f java-tools.concurrency.File
---@param i integer
---@return integer|nil
function M.stmt_last(f, i)
  local t = f.toks[i]

  if not t then
    return nil
  end

  local v = (t.t == 'ident' or t.t == 'op') and t.v or ''

  if v == '{' then
    return f:pair(i)
  elseif v == 'if' then
    local close = f:pair(i + 1)
    local last = close and M.stmt_last(f, close + 1)

    return last and (f:is(last + 1, 'else') and M.stmt_last(f, last + 2) or last)
  elseif LOOPS[v] then
    local close = f:is(i + 1, '(') and f:pair(i + 1)

    return close and M.stmt_last(f, close + 1)
  elseif v == 'do' then
    local last = M.stmt_last(f, i + 1)

    return last and f:is(last + 1, 'while') and f:pair(last + 2) and f:pair(last + 2) + 1
  elseif v == 'try' then
    return M.try_last(f, i)
  elseif v == 'class' or v == 'interface' or v == 'enum' then
    local k = i

    while f.toks[k] and not f:is(k, '{') do
      k = k + 1
    end

    return f:pair(k)
  end

  local k = i

  while f.toks[k] do
    if f:is(k, ';') then
      return k
    elseif f:is(k, '(') or f:is(k, '{') or f:is(k, '[') then
      k = f:pair(k)

      if not k then
        return nil
      end
    end

    k = k + 1
  end
end

---Last token of the `try` statement at token `i`, with its catch and finally blocks.
---@param f java-tools.concurrency.File
---@param i integer
---@return integer|nil
function M.try_last(f, i)
  local k = i + 1

  if f:is(k, '(') then
    k = f:pair(k) and f:pair(k) + 1
  end

  local last = k and f:is(k, '{') and f:pair(k)

  while last and (f:is(last + 1, 'catch') or f:is(last + 1, 'finally')) do
    local open = f:is(last + 1, 'catch') and f:pair(last + 2) + 1 or last + 2
    last = f:is(open, '{') and f:pair(open)
  end

  return last or nil
end

---Statements of the block opened at token `open`, as `{ first, last }` token ranges.
---@param f java-tools.concurrency.File
---@param open integer
---@return { [1]: integer, [2]: integer }[]|nil
function M.statements(f, open)
  local close = f:pair(open)
  local out, k = {}, open + 1

  while close and k < close do
    local last = M.stmt_last(f, k)

    if not last or last > close then
      return nil
    end

    out[#out + 1] = { k, last }
    k = last + 1
  end

  return out
end

---Whether the statement at tokens `a` to `b` leaves the block: return, throw, break or
---continue.
---@param f java-tools.concurrency.File
---@param a integer
---@return boolean
function M.leaves(f, a)
  local v = f.toks[a].v

  return f.toks[a].t == 'ident' and (v == 'return' or v == 'throw' or v == 'break' or v == 'continue')
end

---@param line string
---@return boolean
local function is_comment(line)
  return line:find('^%s*/%*') ~= nil or line:find('^%s*%*') ~= nil or line:find('^%s*//') ~= nil
end

---An edit that removes tokens `a` to `b`. When they sit alone on their lines, the lines
---go too, with the comment lines right above and one blank line below.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@return table
function M.delete(f, a, b)
  local s, e = f.toks[a].s, f.toks[b].e + 1
  local r1, c1 = scanner.rc(f.starts, s)
  local r2, c2 = scanner.rc(f.starts, e - 1)

  if not f.lines[r1 + 1]:sub(1, c1):find('%S') and not f.lines[r2 + 1]:sub(c2 + 2):find('%S') then
    local row = r1

    while row > 0 and is_comment(f.lines[row]) do
      row = row - 1
    end

    local above = f.lines[row]
    local next_row = r2 + 2
    local blank_above = row == 0 or not above:find('%S') or above:find('{%s*$')

    if blank_above and f.lines[next_row] and not f.lines[next_row]:find('%S') then
      next_row = next_row + 1
    end

    return { s = f.starts[row + 1], e = f.starts[next_row] or #f.text + 1, text = '' }
  end

  return { s = s, e = e, text = '' }
end

---A hint over tokens `a` to `b`.
---@param f java-tools.concurrency.File
---@param a integer
---@param b integer
---@param code string
---@param message string
---@param fix { title: string, edits: table[], bulk?: boolean }
---@return table
function M.hint(f, a, b, code, message, fix)
  return f:problem(a, b, analysis.HINT, 'modern.' .. code, message, fix)
end

return M
