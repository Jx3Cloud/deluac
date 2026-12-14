---@mod java-tools.java.fixes fixes of a whole file in one edit
---
---@brief [[
---Several quick fixes of one buffer, put together as one edit for a "fix all" code action.
---A fix that touches text another already took is left out, an edit two fixes both make
---(a shared import, a logger field) is taken once, and the edits come out as LSP edits.
---
---An edit is `{ s, e, text }` in 1-based byte offsets, end exclusive, or `{ raw }` with a
---ready LSP edit.
---@brief ]]

local lsputil = require('java-tools.java.lsputil')

local M = {}

---Edits of a fix as LSP text edits.
---@param ctx java-tools.server.Ctx
---@param edits table[]
---@return lsp.TextEdit[]
function M.text_edits(ctx, edits)
  local out = {}

  for _, edit in ipairs(edits) do
    out[#out + 1] = edit.raw
      or {
        range = lsputil.range(ctx.starts, ctx.lines, edit.s, edit.e),
        newText = edit.text,
      }
  end

  return out
end

---The workspace edit that applies offset edits to the buffer, with the imports they need.
---@param ctx java-tools.server.Ctx
---@param edits table[]
---@param names? string[] Class names to import.
---@return lsp.WorkspaceEdit
function M.workspace_edit(ctx, edits, names)
  local list = M.text_edits(ctx, edits)

  if names and #names > 0 then
    vim.list_extend(list, require('java-tools.java.imports').edits(ctx.lines, names, { root = ctx.root }))
  end

  return { changes = { [vim.uri_from_bufnr(ctx.buf)] = list } }
end

---Whether two offset edits touch the same text. Inserting at an edge is no conflict.
---@param a table
---@param b table
---@return boolean
local function conflict(a, b)
  if a.s == a.e or b.s == b.e then
    local point, other = a, b

    if b.s == b.e then
      point, other = b, a
    end

    return other.s < point.s and point.s < other.e
  end

  return a.s < b.e and b.s < a.e
end

---Key of an edit, to take the same edit of two fixes once.
---@param edit table
---@return string
local function edit_key(edit)
  return edit.raw and vim.inspect(edit.raw) or ('%d:%d:%s'):format(edit.s, edit.e, edit.text)
end

---First offset of a fix.
---@param p table
---@return integer
local function first_offset(p)
  local first = math.huge

  for _, edit in ipairs(p.fix.edits) do
    first = math.min(first, edit.s or math.huge)
  end

  return first
end

---Whether a fix can be taken beside the edits already taken.
---@param fix table
---@param taken table[]
---@return boolean
local function fits(fix, taken)
  for _, edit in ipairs(fix.edits) do
    for _, other in ipairs(taken) do
      if edit.s and other.s and conflict(edit, other) and edit_key(edit) ~= edit_key(other) then
        return false
      end
    end
  end

  return true
end

---The fixes of `problems` that can all be applied together.
---@param problems { fix?: { bulk?: boolean, edits: table[], imports?: string[] } }[]
---@return table[] edits, integer count, string[] imports
function M.merge(problems)
  local list = vim.tbl_filter(function(p)
    return p.fix and p.fix.bulk
  end, problems)

  table.sort(list, function(a, b)
    return first_offset(a) < first_offset(b)
  end)

  local taken, seen, count, imports = {}, {}, 0, {}

  for _, p in ipairs(list) do
    if fits(p.fix, taken) then
      count = count + 1

      for _, edit in ipairs(p.fix.edits) do
        if not seen[edit_key(edit)] then
          seen[edit_key(edit)] = true
          taken[#taken + 1] = edit
        end
      end

      for _, name in ipairs(p.fix.imports or {}) do
        if not vim.list_contains(imports, name) then
          imports[#imports + 1] = name
        end
      end
    end
  end

  return taken, count, imports
end

return M
