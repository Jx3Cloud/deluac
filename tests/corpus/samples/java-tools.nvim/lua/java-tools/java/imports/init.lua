---@mod java-tools.java.imports imports in the layout of a careful Java file
---
---@brief [[
---Everything that writes imports goes through here: the head of a new file, an import added
---to an existing file as text or as LSP edits. The layout is the package line, a blank line,
---the import groups in the project's order with a blank line between them, a blank line,
---then the type. An import that is already there, a class of java.lang or of the file's own
---package adds nothing.
---
---A file whose imports already look the way this module writes them gets its import section
---rebuilt with the new ones in place. Any other layout stays as its author wrote it: each
---new import goes in sorted place in the group of its kind.
---
---Imports are names like `org.junit.jupiter.api.Test`; a static one is written
---`static org.junit.jupiter.api.Assertions.assertEquals`.
---@brief ]]

local layout = require('java-tools.java.imports.layout')
local place = require('java-tools.java.imports.place')
local source = require('java-tools.java.imports.source')

local M = {}

M.DEFAULT_ORDER = layout.DEFAULT_ORDER

---The package of a class name.
---@param name string
---@return string
local function package_of(name)
  return name:match('^(.*)%.[^.]+$') or ''
end

---Whether `imp` is covered by an existing import or one of its wildcards.
---@param have java-tools.java.imports.Import[]
---@param imp java-tools.java.imports.Import
---@return boolean
local function covered(have, imp)
  local wild = package_of(imp.name) .. '.*'

  for _, h in ipairs(have) do
    if h.static == imp.static and (h.name == imp.name or h.name == wild) then
      return true
    end
  end

  return false
end

---The imports of `names` that a file of package `pkg` with imports `have` still needs.
---@param names string[]
---@param pkg string|nil
---@param have java-tools.java.imports.Import[]
---@return java-tools.java.imports.Import[]
local function missing(names, pkg, have)
  local out = {}
  local list = vim.list_extend({}, have)

  for _, full in ipairs(names) do
    local imp = layout.parse(full)
    local skip = not imp.static and (imp.name:match('^java%.lang%.[%w_]+$') or package_of(imp.name) == (pkg or false))

    if not skip and not covered(list, imp) then
      table.insert(out, imp)
      table.insert(list, imp)
    end
  end

  return out
end

---The head of a new file: the package line and the imports, each followed by a blank line.
---@param pkg string|nil Package, empty or nil for the default package.
---@param imports string[]
---@param opts? java-tools.java.imports.Opts
---@return string[] lines Empty when there is neither a package nor an import.
function M.header(pkg, imports, opts)
  pkg = pkg ~= '' and pkg or nil

  local lines = {}

  if pkg then
    vim.list_extend(lines, { 'package ' .. pkg .. ';', '' })
  end

  local list = layout.lines(missing(imports, pkg, {}), layout.order(opts))

  if #list > 0 then
    vim.list_extend(lines, list)
    table.insert(lines, '')
  end

  return lines
end

---`lines` with `section` in place of the import rows.
---@param lines string[]
---@param head java-tools.java.imports.Head
---@param section string[]
---@param pad_head boolean Add the blank line below the package line when the file has none.
---@param pad_tail boolean Add the blank line above the type when the file has none.
---@return string[]
local function splice(lines, head, section, pad_head, pad_tail)
  local out = vim.list_slice(lines, 1, head.first - 1)

  if pad_head and head.package_row == head.first - 1 then
    table.insert(out, '')
  end

  vim.list_extend(out, section)

  if pad_tail and lines[head.last + 1] and not source.blank(lines[head.last + 1]) then
    table.insert(out, '')
  end

  return vim.list_extend(out, lines, head.last + 1)
end

---The first import of a file that has none, with a blank line on each side.
---@param lines string[]
---@param head java-tools.java.imports.Head
---@param block string[]
---@return string[]
local function first_block(lines, head, block)
  local at = head.top
  local out = vim.list_slice(lines, 1, at - 1)

  if head.package_row then
    at = head.package_row + 1

    while source.blank(lines[at]) do
      at = at + 1
    end

    out = vim.list_slice(lines, 1, head.package_row)
    table.insert(out, '')
  elseif at > 1 and not source.blank(lines[at - 1]) then
    table.insert(out, '')
  end

  vim.list_extend(out, block)
  table.insert(out, '')

  return vim.list_extend(out, lines, at)
end

---Whether the import section is exactly what this module writes for its imports.
---@param section string[]
---@param imports java-tools.java.imports.Import[]
---@param order string[]
---@return boolean
local function canonical(section, imports, order)
  return vim.deep_equal(section, layout.lines(imports, order))
end

---The lines of a file with the imports of `names` added.
---@param lines string[]
---@param names string[]
---@param opts? java-tools.java.imports.Opts
---@return string[] lines The same table when nothing is missing.
local function plan(lines, names, opts)
  local head = source.parse(lines)
  local have = source.list(head)
  local fresh = missing(names, head.package, have)

  if #fresh == 0 then
    return lines
  end

  local order = layout.order(opts)

  if not head.first then
    return first_block(lines, head, layout.lines(fresh, order))
  end

  local section = source.section(head, lines)

  if canonical(section, have, order) then
    return splice(lines, head, layout.lines(vim.list_extend(have, fresh), order), true, true)
  end

  local rows, appended = place.insert(section, head, fresh, order)

  return splice(lines, head, rows, false, appended)
end

---The imports of `names` that `text` still lacks, added.
---@param text string
---@param names string[]
---@param opts? java-tools.java.imports.Opts
---@return string
function M.add(text, names, opts)
  local lines = vim.split(text, '\n', { plain = true })
  local out = plan(lines, names, opts)

  return out == lines and text or table.concat(out, '\n')
end

---Whether a removable import is still used: its simple name appears outside the imports.
---@param imp java-tools.java.imports.Import
---@param body string The file without its import lines.
---@return boolean
local function used(imp, body)
  local simple = imp.name:match('([%w_*]+)$')

  return simple ~= '*' and body:find('%f[%w_]' .. simple .. '%f[^%w_]') ~= nil
end

---Removes the imports of `names` that nothing in `text` uses anymore, then closes the gaps
---they leave: one blank line at most between what remains, none above the first line.
---A name matches its normal and its static import; a wildcard name always goes.
---@param text string
---@param names string[]
---@return string
function M.drop_unused(text, names)
  local lines = vim.split(text, '\n', { plain = true })
  local head = source.parse(lines)
  local wanted, drop = {}, {}

  for _, name in ipairs(names) do
    wanted[name] = true
  end

  local rows = {}

  for _, e in ipairs(head.imports) do
    rows[e.row] = true
  end

  local body = {}

  for i, line in ipairs(lines) do
    if not rows[i] then
      body[#body + 1] = line
    end
  end

  body = table.concat(body, '\n')

  for _, e in ipairs(head.imports) do
    if wanted[e.imp.name] and not used(e.imp, body) then
      drop[e.row] = true
    end
  end

  if not next(drop) then
    return text
  end

  -- The head ends at the first line of code after the last import.
  local stop = head.last + 1

  while lines[stop] and source.blank(lines[stop]) do
    stop = stop + 1
  end

  local out = {}

  for i, line in ipairs(lines) do
    local gap = i < stop and source.blank(line) and (#out == 0 or source.blank(out[#out]))

    if not drop[i] and not gap then
      out[#out + 1] = line
    end
  end

  return table.concat(out, '\n')
end

---One edit that turns `old` into `new`: the lines between the common tail and head. The tail
---counts first, so an insertion sits as early as it can and clear of what other edits add above
---the type.
---@param old string[]
---@param new string[]
---@return lsp.TextEdit
local function diff(old, new)
  local tail = 0

  while tail < #old and tail < #new and old[#old - tail] == new[#new - tail] do
    tail = tail + 1
  end

  local head = 0

  while head < #old - tail and head < #new - tail and old[head + 1] == new[head + 1] do
    head = head + 1
  end

  local text = table.concat(new, '\n', head + 1, #new - tail)

  if tail > 0 then
    local to = { line = #old - tail, character = 0 }

    return {
      range = { start = { line = head, character = 0 }, ['end'] = to },
      newText = text == '' and '' or text .. '\n',
    }
  end

  -- The change reaches the end of the file, so there is no next line to stop at.
  local last = { line = math.max(#old - 1, 0), character = #(old[#old] or '') }

  if head < #old then
    return { range = { start = { line = head, character = 0 }, ['end'] = last }, newText = text }
  end

  return { range = { start = last, ['end'] = last }, newText = '\n' .. text }
end

---LSP edits that import every name of `names` the file doesn't import yet, in one edit
---that covers the changed lines.
---@param lines string[]
---@param names string[]
---@param opts? java-tools.java.imports.Opts
---@return lsp.TextEdit[]
function M.edits(lines, names, opts)
  local out = plan(lines, names, opts)

  if out == lines then
    return {}
  end

  return { diff(lines, out) }
end

return M
