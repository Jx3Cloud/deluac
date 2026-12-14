---@mod java-tools.tools.generate.javadoc doc comment skeletons
---
---@brief [[
---Writes the doc comment of the method, constructor, class or record under the cursor: a `@param` per
---parameter (per component for a record), a `@param <T>` per type parameter of a class, method or
---constructor, a `@return` unless the method is void, and a `@throws` per declared exception, all with
---empty descriptions to fill in.
---
---The form follows the project's Java. Java 23 and later write Markdown comments, `///` on every line (JEP 467).
---Older projects, and ones whose Java isn't known, write `/** */`. A method with @Override gets
---`{@inheritDoc}` in the `/** */` form, and nothing on Java 23 and later, where the comment is inherited anyway.
---A declaration that already has a doc comment is left alone.
---@brief ]]

local scanner = require('java-tools.java.scanner')

local M = {}

-- The first release that writes Markdown doc comments, JEP 467.
local MARKDOWN = 23

---A method or a type, with the rows it covers.
---@class java-tools.javadoc.Target
---@field kind 'method'|'constructor'|'type'
---@field decl java-tools.java.Method|java-tools.java.Type
---@field first integer 0-based row of the declaration, its annotations included.
---@field last integer 0-based row it ends on.

---@param file java-tools.java.File
---@param starts integer[]
---@return java-tools.javadoc.Target[]
local function targets(file, starts)
  local list = {}

  for _, t in ipairs(file.all_types) do
    table.insert(list, { kind = 'type', decl = t, first = scanner.rc(starts, t.s), last = scanner.rc(starts, t.e) })

    for _, m in ipairs(t.methods) do
      local first = m.annotations[1] and m.annotations[1].row or m.row
      local last = m.body_e and scanner.rc(starts, m.body_e) or m.row

      table.insert(list, { kind = m.constructor and 'constructor' or 'method', decl = m, first = first, last = last })
    end
  end

  return list
end

---The innermost method, constructor or type around `row`: a method wins over its class.
---@param text string
---@param row integer 0-based
---@return java-tools.javadoc.Target|nil
function M.target_at(text, row)
  local starts = scanner.line_starts(text)
  local best

  for _, t in ipairs(targets(scanner.scan(text), starts)) do
    if t.first <= row and row <= t.last then
      local deeper = not best
        or (t.kind ~= 'type' and best.kind == 'type')
        or (t.kind == best.kind and t.first >= best.first)

      if deeper then
        best = t
      end
    end
  end

  return best
end

---Whether a doc comment, `/** */` or `///`, ends right above `row`, blank lines aside.
---@param lines string[]
---@param row integer 0-based row of the declaration
---@return boolean
function M.has_doc(lines, row)
  for r = row, 1, -1 do
    local line = vim.trim(lines[r])

    if line ~= '' then
      if vim.startswith(line, '///') then
        return true
      elseif not vim.endswith(line, '*/') then
        return false
      end

      for up = r, 1, -1 do
        if lines[up]:find('/*', 1, true) then
          local open = vim.trim(lines[up])

          return open:sub(1, 3) == '/**' and open:sub(1, 4) ~= '/**/'
        end
      end

      return false
    end
  end

  return false
end

---The tag lines of a declaration, empty descriptions left out.
---@param t java-tools.javadoc.Target
---@return string[]
local function tags(t)
  local d = t.decl
  local list = {}

  if t.kind == 'type' then
    for _, g in ipairs(d.generics or {}) do
      table.insert(list, '@param <' .. g .. '>')
    end

    for _, c in ipairs(d.components) do
      table.insert(list, '@param ' .. c.name)
    end

    return list
  end

  for _, g in ipairs(d.generics or {}) do
    table.insert(list, '@param <' .. g .. '>')
  end

  for _, p in ipairs(d.params) do
    table.insert(list, '@param ' .. p.name)
  end

  if t.kind == 'method' and d.type ~= 'void' then
    table.insert(list, '@return')
  end

  for _, ex in ipairs(d.throws or {}) do
    table.insert(list, '@throws ' .. ex)
  end

  return list
end

---The doc comment for a declaration, one string per line, or why there is none to write.
---@param t java-tools.javadoc.Target
---@param java integer|nil The project's Java major.
---@return string[]|nil lines, string|nil reason
function M.comment(t, java)
  local markdown = java ~= nil and java >= MARKDOWN
  local override = t.kind == 'method' and scanner.find(t.decl.annotations, 'Override') ~= nil

  if override and markdown then
    return nil, 'An @Override method inherits its docs on Java ' .. MARKDOWN .. ' and later'
  end

  local body = override and { '{@inheritDoc}' } or { '' }
  local list = tags(t)

  if #list > 0 and not override then
    table.insert(body, '')
    vim.list_extend(body, list)
  end

  if markdown then
    return vim.tbl_map(function(l)
      return (('/// ' .. l):gsub('%s+$', ''))
    end, body)
  end

  local out = { '/**' }

  for _, l in ipairs(body) do
    table.insert(out, ((' * ' .. l):gsub('%s+$', '')))
  end

  table.insert(out, ' */')

  return out
end

---Edits that put the doc comment above the declaration around `row`, or why they can't.
---@param text string
---@param lines string[]
---@param row integer 0-based cursor row
---@param java integer|nil
---@return lsp.TextEdit[]|nil edits, string|nil reason, integer|nil summary_row 0-based row of the summary line
function M.edits(text, lines, row, java)
  local t = M.target_at(text, row)

  if not t then
    return nil, 'Put the cursor in a method, constructor, class or record'
  end

  if M.has_doc(lines, t.first) then
    return nil, t.decl.name .. ' already has a doc comment'
  end

  local comment, reason = M.comment(t, java)

  if not comment then
    return nil, reason
  end

  local indent = lines[t.first + 1]:match('^%s*')
  local at = { line = t.first, character = 0 }
  local out = vim.tbl_map(function(l)
    return indent .. l
  end, comment)

  return { { range = { start = at, ['end'] = at }, newText = table.concat(out, '\n') .. '\n' } }, nil, t.first + 1
end

---Writes the doc comment of the declaration under the cursor and starts typing its summary.
function M.run()
  local util = require('java-tools.core.util')
  local buf = vim.api.nvim_get_current_buf()
  local lines = vim.api.nvim_buf_get_lines(buf, 0, -1, false)
  local text = table.concat(lines, '\n')
  local row = vim.api.nvim_win_get_cursor(0)[1] - 1
  local project = require('java-tools.core.project').of(buf)
  local java = require('java-tools.core.version').java(project.java_version)
  local edits, reason, summary = M.edits(text, lines, row, java)

  if not edits then
    util.warn(reason)
    return
  end

  vim.lsp.util.apply_text_edits(edits, buf, 'utf-16')
  vim.api.nvim_win_set_cursor(0, { summary + 1, 0 })
  vim.cmd('startinsert!')
  vim.api.nvim_feedkeys(' ', 'n', false)
end

return M
