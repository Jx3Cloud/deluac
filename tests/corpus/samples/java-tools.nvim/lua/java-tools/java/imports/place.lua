---@mod java-tools.java.imports.place imports into a layout the file already has
---
---@brief [[
---Puts new imports into the import section of a file whose layout isn't the one this
---module writes, without moving any import that is there. Each goes in sorted place in the
---group of its kind; a kind with no group starts one, set apart by blank lines.
---@brief ]]

local layout = require('java-tools.java.imports.layout')
local source = require('java-tools.java.imports.source')

local M = {}

---@class java-tools.java.imports.Row
---@field text string
---@field imp? java-tools.java.imports.Import
---@field key? integer

---@class java-tools.java.imports.Block
---@field from integer
---@field to integer
---@field keys table<integer, boolean>
---@field min integer
---@field max integer
---@field distinct integer

---The runs of lines without a blank line that hold imports.
---@param rows java-tools.java.imports.Row[]
---@return java-tools.java.imports.Block[]
local function blocks(rows)
  local out, cur = {}, nil

  for i, row in ipairs(rows) do
    if source.blank(row.text) then
      cur = nil
    else
      if not cur then
        cur = { from = i, keys = {}, min = math.huge, max = -1, distinct = 0 }
        table.insert(out, cur)
      end

      cur.to = i

      if row.key then
        if not cur.keys[row.key] then
          cur.keys[row.key] = true
          cur.distinct = cur.distinct + 1
        end

        cur.min, cur.max = math.min(cur.min, row.key), math.max(cur.max, row.key)
      end
    end
  end

  return vim.tbl_filter(function(b)
    return b.distinct > 0
  end, out)
end

---The block that takes an import of group `key`: one holding that group, or a block that mixes groups
---and spans it.
---@param list java-tools.java.imports.Block[]
---@param key integer
---@return java-tools.java.imports.Block|nil
local function target(list, key)
  for _, b in ipairs(list) do
    if b.keys[key] then
      return b
    end
  end

  for _, b in ipairs(list) do
    if b.distinct > 1 and b.min < key and key < b.max then
      return b
    end
  end
end

---Whether the imports of `block` of one kind are in the order of their groups. A block that is only
---sorted by name, whatever the groups, is kept in that order.
---@param rows java-tools.java.imports.Row[]
---@param block java-tools.java.imports.Block
---@param static boolean
---@return boolean
local function by_group(rows, block, static)
  local last = 0

  for i = block.from, block.to do
    local row = rows[i]

    if row.imp and row.imp.static == static then
      if row.key < last then
        return false
      end

      last = row.key
    end
  end

  return true
end

---Where `imp` goes in `block`: before the first import of its kind that sorts after it, else after the
---last one of its kind.
---@param rows java-tools.java.imports.Row[]
---@param block java-tools.java.imports.Block
---@param imp java-tools.java.imports.Import
---@param key integer
---@return integer index
local function slot(rows, block, imp, key)
  local last = block.to + 1
  local grouped = by_group(rows, block, imp.static)

  for i = block.from, block.to do
    local row = rows[i]

    if row.imp and row.imp.static == imp.static then
      if grouped and row.key ~= key then
        if row.key > key then
          return i
        end
      elseif layout.before(imp, row.imp) then
        return i
      end

      last = i + 1
    end
  end

  return last
end

---Adds `fresh` to the section lines in place. `rows` start as the lines of the section.
---@param section string[]
---@param head java-tools.java.imports.Head
---@param fresh java-tools.java.imports.Import[]
---@param order string[]
---@return string[] rows
---@return boolean appended Whether a new group went after the last import.
function M.insert(section, head, fresh, order)
  local rows = {}
  local first = head.first

  for i, text in ipairs(section) do
    rows[i] = { text = text }
  end

  for _, e in ipairs(head.imports) do
    rows[e.row - first + 1].imp = e.imp
    rows[e.row - first + 1].key = layout.key(order, e.imp)
  end

  table.sort(fresh, function(a, b)
    local ka, kb = layout.key(order, a), layout.key(order, b)

    return ka == kb and layout.before(a, b) or ka < kb
  end)

  local appended = false

  for _, imp in ipairs(fresh) do
    local key = layout.key(order, imp)
    local row = { text = layout.line(imp), imp = imp, key = key }
    local list = blocks(rows)
    local block = target(list, key)

    if block then
      table.insert(rows, slot(rows, block, imp, key), row)
    else
      local after

      for _, b in ipairs(list) do
        if b.min > key then
          after = b
          break
        end
      end

      if after then
        table.insert(rows, after.from, { text = '' })
        table.insert(rows, after.from, row)
      else
        table.insert(rows, { text = '' })
        table.insert(rows, row)
        appended = true
      end
    end
  end

  return vim.tbl_map(function(r)
    return r.text
  end, rows), appended
end

return M
