---@mod java-tools.tools.database.grid result grid layout
---
---@brief [[
---Turns a result set into aligned text lines, with the byte range of every cell so
---the results buffer can find the cell under the cursor and dim NULLs. Wide values
---are cut to `max_width` display columns, newlines show as `↵`.
---
---Also writes rows as CSV, JSON or INSERT statements for yanking.
---@brief ]]

local M = {}

M.NULL = 'NULL'
local SEP = ' │ '
local CROSS = '─┼─'

---Display text of one value.
---@param v any
---@return string text, boolean is_null
function M.cell(v)
  if v == nil or v == vim.NIL then
    return M.NULL, true
  end

  if type(v) == 'boolean' then
    return v and 'true' or 'false', false
  end

  local s = tostring(v)

  if type(v) == 'number' and math.floor(v) == v and math.abs(v) < 2 ^ 53 then
    s = ('%d'):format(v)
  end

  return (s:gsub('\r?\n', '↵'):gsub('\t', '  ')), false
end

---Cuts `s` to `width` display columns, ending in `…` when cut.
---@param s string
---@param width integer
---@return string
local function cut(s, width)
  if vim.fn.strdisplaywidth(s) <= width then
    return s
  end

  local chars = vim.fn.split(s, '\\zs')
  local out, w = {}, 0

  for _, ch in ipairs(chars) do
    local cw = vim.fn.strdisplaywidth(ch)

    if w + cw > width - 1 then
      break
    end

    table.insert(out, ch)
    w = w + cw
  end

  return table.concat(out) .. '…'
end

---@param s string
---@param width integer
---@param right boolean
---@return string
local function pad(s, width, right)
  local gap = width - vim.fn.strdisplaywidth(s)

  if gap <= 0 then
    return s
  end

  return right and (string.rep(' ', gap) .. s) or (s .. string.rep(' ', gap))
end

---@class java-tools.db.Layout
---@field lines string[]
---@field header integer Rows before the data: the names and the rule.
---@field cells integer[][][] Per data row, per column, `{ start, end }` byte columns (0-based, end exclusive).
---@field nulls { [1]: integer, [2]: integer, [3]: integer }[] `{ line, start, end }` of NULL cells.
---@field widths integer[]

---Lays out a result set.
---@param columns { name: string, type?: string }[]
---@param rows any[][]
---@param opts? { max_width?: integer, offset?: integer, changed?: table<string, any> }
---@return java-tools.db.Layout
function M.layout(columns, rows, opts)
  opts = opts or {}
  local max = opts.max_width or 40
  local n = #columns
  local widths = {}
  local texts = {}
  local numeric = {}

  for c = 1, n do
    widths[c] = math.min(vim.fn.strdisplaywidth(columns[c].name), max)
    local t = (columns[c].type or ''):upper()
    numeric[c] = t:match('INT')
      or t:match('NUM')
      or t:match('DEC')
      or t:match('FLOAT')
      or t:match('DOUBLE')
      or t:match('REAL')
      or t:match('SERIAL')
  end

  for r, row in ipairs(rows) do
    texts[r] = {}

    for c = 1, n do
      local key = r .. ':' .. c
      local v = row[c]

      if opts.changed and opts.changed[key] ~= nil then
        v = opts.changed[key]
      end

      local s, is_null = M.cell(v)
      s = cut(s, max)
      texts[r][c] = { s, is_null }
      widths[c] = math.max(widths[c], vim.fn.strdisplaywidth(s))
    end
  end

  local lines, cells, nulls = {}, {}, {}

  local head = {}

  for c = 1, n do
    head[c] = pad(cut(columns[c].name, max), widths[c], false)
  end

  table.insert(lines, ' ' .. table.concat(head, SEP))

  local rule = {}

  for c = 1, n do
    rule[c] = string.rep('─', widths[c])
  end

  table.insert(lines, '─' .. table.concat(rule, CROSS) .. '─')

  for r = 1, #rows do
    local parts = {}
    local ranges = {}
    local col = 1 -- byte column, after the leading space

    for c = 1, n do
      local s, is_null = texts[r][c][1], texts[r][c][2]
      local padded = pad(s, widths[c], numeric[c] and not is_null)
      local s_start = col + (padded:find(s, 1, true) or 1) - 1
      ranges[c] = { col, col + #padded }

      if is_null then
        table.insert(nulls, { #lines, s_start, s_start + #s })
      end

      parts[c] = padded
      col = col + #padded + #SEP
    end

    table.insert(lines, ' ' .. table.concat(parts, SEP))
    cells[r] = ranges
  end

  return { lines = lines, header = 2, cells = cells, nulls = nulls, widths = widths }
end

---Column index under a byte column of a data row.
---@param layout java-tools.db.Layout
---@param r integer data row, 1-based
---@param col integer byte column, 0-based
---@return integer|nil
function M.column_at(layout, r, col)
  local ranges = layout.cells[r]

  if not ranges then
    return nil
  end

  for c, range in ipairs(ranges) do
    if col < range[2] + 1 then
      return c
    end
  end

  return #ranges
end

---@param v any
---@return string
local function csv_value(v)
  if v == nil or v == vim.NIL then
    return ''
  end

  local s = tostring(v)

  if s:find('[,"\n\r]') then
    s = '"' .. s:gsub('"', '""') .. '"'
  end

  return s
end

---@param columns { name: string }[]
---@param rows any[][]
---@param header? boolean
---@return string
function M.csv(columns, rows, header)
  local out = {}

  if header ~= false then
    table.insert(
      out,
      table.concat(
        vim.tbl_map(function(c)
          return csv_value(c.name)
        end, columns),
        ','
      )
    )
  end

  for _, row in ipairs(rows) do
    local vals = {}

    for c = 1, #columns do
      vals[c] = csv_value(row[c])
    end

    table.insert(out, table.concat(vals, ','))
  end

  return table.concat(out, '\n')
end

---@param columns { name: string }[]
---@param rows any[][]
---@return string
function M.json(columns, rows)
  local list = {}

  for _, row in ipairs(rows) do
    local obj = {}

    for c, col in ipairs(columns) do
      obj[col.name] = row[c] == nil and vim.NIL or row[c]
    end

    table.insert(list, obj)
  end

  return vim.json.encode(#list == 1 and list[1] or list)
end

---The SQL dialect of a database, from the product name the driver reports.
---Only SQL Server writes literals differently.
---@param product string|nil
---@return 'mssql'|nil
function M.dialect(product)
  if product and product:find('SQL Server', 1, true) then
    return 'mssql'
  end
end

---A SQL literal for a value. SQL Server gets N'' strings, so unicode survives, and 1/0 booleans.
---@param v any
---@param dialect? 'mssql'
---@return string
function M.literal(v, dialect)
  if v == nil or v == vim.NIL then
    return 'NULL'
  end

  if type(v) == 'number' then
    return M.cell(v)
  end

  if type(v) == 'boolean' then
    if dialect == 'mssql' then
      return v and '1' or '0'
    end

    return v and 'TRUE' or 'FALSE'
  end

  local quoted = "'" .. tostring(v):gsub("'", "''") .. "'"

  return dialect == 'mssql' and ('N' .. quoted) or quoted
end

---INSERT statements for rows.
---@param table_name string
---@param columns { name: string }[]
---@param rows any[][]
---@param dialect? 'mssql'
---@return string
function M.inserts(table_name, columns, rows, dialect)
  local names = table.concat(
    vim.tbl_map(function(c)
      return c.name
    end, columns),
    ', '
  )
  local out = {}

  for _, row in ipairs(rows) do
    local vals = {}

    for c = 1, #columns do
      vals[c] = M.literal(row[c], dialect)
    end

    table.insert(out, ('INSERT INTO %s (%s) VALUES (%s);'):format(table_name, names, table.concat(vals, ', ')))
  end

  return table.concat(out, '\n')
end

---UPDATE statements for edited cells, keyed by primary key columns.
---@param table_name string
---@param columns { name: string, column?: string }[]
---@param rows any[][]
---@param changed table<string, any> `row:col` to new value
---@param pk string[] primary key column names
---@param dialect? 'mssql'
---@return string[]|nil statements, string|nil err
function M.updates(table_name, columns, rows, changed, pk, dialect)
  if #pk == 0 then
    return nil, table_name .. ' has no primary key, so edited rows cannot be found again'
  end

  local by_row = {}

  for key, v in pairs(changed) do
    local r, c = key:match('^(%d+):(%d+)$')
    r, c = tonumber(r), tonumber(c)
    by_row[r] = by_row[r] or {}
    by_row[r][c] = v
  end

  local index = {}

  for c, col in ipairs(columns) do
    index[(col.column ~= '' and col.column or col.name):lower()] = c
  end

  local out = {}
  local rownums = vim.tbl_keys(by_row)
  table.sort(rownums)

  for _, r in ipairs(rownums) do
    local sets, where = {}, {}
    local cols = vim.tbl_keys(by_row[r])
    table.sort(cols)

    for _, c in ipairs(cols) do
      local col = columns[c]
      table.insert(
        sets,
        ('%s = %s'):format(
          col.column ~= nil and col.column ~= '' and col.column or col.name,
          M.literal(by_row[r][c], dialect)
        )
      )
    end

    for _, k in ipairs(pk) do
      local c = index[k:lower()]

      if not c then
        return nil, 'The result does not include the primary key column ' .. k
      end

      table.insert(where, ('%s = %s'):format(k, M.literal(rows[r][c], dialect)))
    end

    table.insert(
      out,
      ('UPDATE %s SET %s WHERE %s'):format(table_name, table.concat(sets, ', '), table.concat(where, ' AND '))
    )
  end

  return out
end

return M
