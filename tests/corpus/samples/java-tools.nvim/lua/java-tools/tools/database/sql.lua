---@mod java-tools.tools.database.sql statements in a console
---
---@brief [[
---Splits SQL text into statements on `;`, skipping strings, quoted names, comments
---and Postgres `$$` bodies, and finds the one under the cursor. Also tells the
---completion what fits at the cursor: tables after FROM/JOIN, columns after `alias.`.
---
---Procedural blocks (PL/SQL, T-SQL, MySQL triggers and procedures) keep their inner
---`;`: a block ends at the `;` after its last END. A line holding only `/` or `GO`
---always ends a statement, like SQL*Plus and SQL Server tools.
---@brief ]]

local M = {}

---@class java-tools.db.Statement
---@field text string Without the trailing `;`.
---@field srow integer 0-based first row.
---@field erow integer 0-based last row.

---Whether a statement starting at `head` is a procedural block whose inner `;` don't end it.
---@param head string upper-cased start of the statement
---@return boolean
local function starts_block(head)
  head = head:gsub('%s+', ' ')

  if head:match('^BEGIN ?;') or head:match('^BEGIN TRAN') or head:match('^BEGIN WORK') then
    return false
  end

  if head:match('^BEGIN%f[^%w_]') or head:match('^DECLARE%f[^%w_]') then
    return true
  end

  local create = head:match('^CREATE (.*)$')

  if not create then
    return false
  end

  create = create:gsub('^OR REPLACE ', ''):gsub('^OR ALTER ', ''):gsub('^NONEDITIONABLE ', ''):gsub('^EDITIONABLE ', '')
  create = create:gsub('^DEFINER ?= ?%S+ ', '')

  for _, kind in ipairs { 'PROCEDURE', 'FUNCTION', 'TRIGGER', 'PACKAGE', 'TYPE BODY', 'PROC' } do
    if create:match('^' .. kind .. '%f[^%w_]') then
      return true
    end
  end

  return false
end

---A line that is only `/` or `GO` ends a statement.
---@param line string
---@return boolean
local function is_terminator_line(line)
  local t = vim.trim(line)
  return t == '/' or t:upper() == 'GO'
end

---Splits text into statements. Empty ones are dropped.
---@param text string
---@return java-tools.db.Statement[]
function M.split(text)
  local out = {}
  local i, n = 1, #text
  local start, row, srow = 1, 0, 0

  -- Block tracking of the current statement.
  local fresh = true
  local block, depth, closed, dollar = false, 0, false, false

  local function reset()
    fresh = true
    block, depth, closed, dollar = false, 0, false, false
  end

  local function push(stop)
    local s = text:sub(start, stop)
    local trimmed = vim.trim(s)

    -- Statements that are only comments don't count.
    local code = trimmed:gsub('%-%-[^\n]*', ''):gsub('/%*.-%*/', '')

    if vim.trim(code) ~= '' then
      -- The first row is where the first non-blank character is.
      local lead = s:match('^(%s*)')
      local _, nl = lead:gsub('\n', '')
      local body_rows = select(2, trimmed:gsub('\n', ''))
      table.insert(out, { text = trimmed, srow = srow + nl, erow = srow + nl + body_rows })
    end
  end

  while i <= n do
    local c = text:sub(i, i)
    local two = text:sub(i, i + 1)

    if c == '\n' then
      row = row + 1
      i = i + 1

      local eol = text:find('\n', i, true) or n + 1

      if is_terminator_line(text:sub(i, eol - 1)) then
        push(i - 2)
        start = eol + 1
        srow = row + 1
        reset()
        i = eol
      end
    elseif two == '--' then
      local e = text:find('\n', i, true) or n + 1
      i = e
    elseif two == '/*' then
      local e = text:find('*/', i + 2, true) or n - 1
      local _, nl = text:sub(i, e + 1):gsub('\n', '')
      row = row + nl
      i = e + 2
    elseif c == "'" or c == '"' or c == '`' then
      local j = i + 1

      while j <= n do
        local d = text:sub(j, j)

        if d == '\n' then
          row = row + 1
        end

        if d == c then
          if text:sub(j + 1, j + 1) == c then
            j = j + 2
          else
            break
          end
        elseif d == '\\' and c == "'" then
          j = j + 2
        else
          j = j + 1
        end
      end

      i = j + 1
    elseif c == '$' and text:match('^%$[%w_]*%$', i) then
      local tag = text:match('^(%$[%w_]*%$)', i)
      local e = text:find(tag, i + #tag, true)
      local stop = e and (e + #tag - 1) or n
      local _, nl = text:sub(i, stop):gsub('\n', '')
      row = row + nl
      dollar = true
      fresh = false
      i = stop + 1
    elseif c == ';' then
      if block and not (depth == 0 and (closed or dollar)) then
        i = i + 1
      else
        -- PL/SQL needs the `;` after END, so blocks keep theirs.
        push(block and i or i - 1)
        start = i + 1
        srow = row
        reset()
        i = i + 1
      end
    elseif c:match('[%a_]') then
      local word = text:match('^[%w_$#]+', i)
      local upper = word:upper()

      if fresh then
        fresh = false
        block = starts_block(text:sub(i, i + 200):upper())
      end

      if block then
        if upper == 'BEGIN' or upper == 'CASE' then
          depth = depth + 1
        elseif upper == 'END' then
          local nxt = (text:match('^%s+([%a_]+)', i + 3) or ''):upper()

          -- END IF, END LOOP and the like close constructs that were never counted.
          if not (nxt == 'IF' or nxt == 'LOOP' or nxt == 'WHILE' or nxt == 'REPEAT' or nxt == 'FOR') then
            depth = math.max(depth - 1, 0)

            if depth == 0 then
              closed = true
            end
          end
        end
      end

      i = i + #word
    else
      if not c:match('%s') then
        fresh = false
      end

      i = i + 1
    end
  end

  push(n)

  return out
end

---The statement under a 0-based row: the one that spans it, else the nearest above.
---@param lines string[]
---@param row integer
---@return java-tools.db.Statement|nil
function M.at(lines, row)
  local stmts = M.split(table.concat(lines, '\n'))
  local best

  for _, s in ipairs(stmts) do
    if row >= s.srow and row <= s.erow then
      return s
    end

    if s.erow < row then
      best = s
    end
  end

  return best or stmts[1]
end

---What fits at the cursor.
---@param before string Statement text up to the cursor.
---@return { kind: 'tables'|'columns'|'any', qualifier?: string }
function M.context(before)
  local qualifier = before:match('([%w_]+)%.[%w_]*$')

  if qualifier then
    return { kind = 'columns', qualifier = qualifier }
  end

  local last = before:gsub('[%w_]*$', ''):match('([%a_]+)%s*$')
  last = last and last:lower()

  if last == 'from' or last == 'join' or last == 'into' or last == 'update' or last == 'table' then
    return { kind = 'tables' }
  end

  return { kind = 'any' }
end

return M
