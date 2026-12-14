---@mod java-tools.java.lsputil LSP shapes for providers
---
---@brief [[
---Builds completion items, ranges, locations and diagnostics for the tools that
---answer through the in-process server.
---@brief ]]

local scanner = require('java-tools.java.scanner')

local M = {}

---LSP position of a 0-based row and byte column in `lines`.
---@param lines string[]
---@param row integer
---@param col integer
---@return lsp.Position
function M.pos(lines, row, col)
  local line = lines[row + 1] or ''
  col = math.max(0, math.min(col, #line))
  local ok, ch = pcall(vim.str_utfindex, line, 'utf-16', col, false)

  return { line = row, character = ok and ch or col }
end

---LSP range between two 1-based buffer offsets (end exclusive).
---@param starts integer[] line starts
---@param lines string[]
---@param s integer
---@param e integer
---@return lsp.Range
function M.range(starts, lines, s, e)
  local r1, c1 = scanner.rc(starts, s)
  local r2, c2 = scanner.rc(starts, e)

  return { start = M.pos(lines, r1, c1), ['end'] = M.pos(lines, r2, c2) }
end

---1-based buffer offset of the cursor in a server context.
---@param ctx java-tools.server.Ctx
---@param starts integer[]
---@return integer
function M.cursor_offset(ctx, starts)
  return (starts[ctx.row + 1] or 1) + ctx.col
end

---Whether the cursor could be inside a string literal, decided from the cursor line and
---without reading the whole file. Completion inside strings is what most providers do,
---and a request outside one should cost them nothing. It may say yes when it is not
---(a quote in a comment), never no when it is: a text block can hold the cursor on a
---line without any quote, so a file with `"""` always answers yes.
---@param ctx java-tools.server.Ctx
---@return boolean
function M.maybe_in_string(ctx)
  local before = ctx.before:gsub('\\.', ''):gsub("'.'", '')
  local _, quotes = before:gsub('"', '')

  return quotes % 2 == 1 or ctx.text:find('"""', 1, true) ~= nil
end

---A completion item that replaces `range` with its text.
---@param it {
---  label: string,
---  kind?: integer,
---  detail?: string,
---  doc?: string,
---  insert?: string,
---  snippet?: boolean,
---  sort?: string
---}
---@param range lsp.Range
---@return lsp.CompletionItem
function M.item(it, range)
  local text = it.insert or it.label

  return {
    label = it.label,
    kind = it.kind,
    detail = it.detail,
    documentation = it.doc and { kind = 'markdown', value = it.doc } or nil,
    sortText = it.sort,
    filterText = it.filter or it.label,
    insertTextFormat = it.snippet and 2 or 1,
    textEdit = { range = range, newText = text },
  }
end

---An LSP location for a file position.
---@param path string
---@param row integer
---@param col integer
---@return lsp.Location
function M.location(path, row, col)
  local p = { line = row, character = col }
  return { uri = vim.uri_from_fname(path), range = { start = p, ['end'] = p } }
end

---Diagnostics in the shape inspections return, as LSP diagnostics.
---@param a lsp.Position
---@param b lsp.Position
local function before(a, b)
  return a.line < b.line or (a.line == b.line and a.character < b.character)
end

---Whether two ranges share a position. A cursor range touching either end counts.
---@param a lsp.Range
---@param b lsp.Range
---@return boolean
function M.overlaps(a, b)
  return not before(a['end'], b.start) and not before(b['end'], a.start)
end

---@param lines string[]
---@param list { row: integer, col: integer, end_col: integer, severity: integer, message: string, code?: string }[]
---@param source string
---@return lsp.Diagnostic[]
function M.diagnostics(lines, list, source)
  local out = {}

  for _, d in ipairs(list) do
    out[#out + 1] = {
      range = { start = M.pos(lines, d.row, d.col), ['end'] = M.pos(lines, d.row, d.end_col) },
      severity = d.severity,
      message = d.message,
      source = source,
      code = d.code,
    }
  end

  return out
end

return M
