---@mod java-tools.tools.analysis.suppress code actions that silence or explain a finding
---
---@brief [[
---Offers, on a line with a finding:
---
---  Suppress    `@SuppressWarnings("Check")` for Error Prone, `@SuppressWarnings("PMD.Rule")`
---              for PMD, `@SuppressFBWarnings("TYPE")` for SpotBugs when its annotations
---              are on the classpath, and for Checkstyle whatever its configuration
---              supports: `@SuppressWarnings("checkstyle:rule")` with a
---              `SuppressWarningsFilter`, or `// CHECKSTYLE:OFF` and `ON` around the line
---              with a `SuppressionCommentFilter`
---  Open docs   the page that explains the rule
---
---An annotation goes on the smallest field, method or type around the line. One that
---is already there gets the new name added to it.
---@brief ]]

local checkstyle = require('java-tools.tools.analysis.checkstyle')
local imports = require('java-tools.java.imports')
local project = require('java-tools.core.project')
local scanner = require('java-tools.java.scanner')
local store = require('java-tools.tools.analysis.store')
local util = require('java-tools.core.util')

local M = {}

M.DOCS_COMMAND = 'java-tools.analysis.docs'
M.ALLOW_COMMAND = 'java-tools.analysis.allow'
M.EXPLAIN_COMMAND = 'java-tools.analysis.explain'

local FB_ANNOTATION = 'edu.umd.cs.findbugs.annotations.SuppressFBWarnings'

---@class java-tools.analysis.Suppression
---@field kind 'annotation'|'comment'
---@field name? string Annotation name, like `SuppressWarnings`.
---@field value? string
---@field import? string

---How a finding can be suppressed in its project, or nil.
---@param root string
---@param f java-tools.analysis.Finding
---@return java-tools.analysis.Suppression|nil
function M.option(root, f)
  if f.tool == 'errorprone' then
    return { kind = 'annotation', name = 'SuppressWarnings', value = f.code }
  elseif f.tool == 'pmd' then
    return { kind = 'annotation', name = 'SuppressWarnings', value = 'PMD.' .. f.code }
  elseif f.tool == 'spotbugs' then
    if project.get(root).text:find('spotbugs-annotations', 1, true) then
      return { kind = 'annotation', name = 'SuppressFBWarnings', value = f.code, import = FB_ANNOTATION }
    end
  elseif f.tool == 'checkstyle' then
    local kind = checkstyle.state(root).kind

    if kind == 'annotation' then
      return { kind = 'annotation', name = 'SuppressWarnings', value = 'checkstyle:' .. f.code:lower() }
    end

    return kind == 'comment' and { kind = 'comment' } or nil
  end
end

---The first and last row of a declaration, with its annotations.
---@param decl { row: integer, annotations: java-tools.java.Annotation[] }
---@param last integer
---@return { first: integer, last: integer, annotations: java-tools.java.Annotation[] }
local function span(decl, last)
  local first = decl.row

  for _, a in ipairs(decl.annotations) do
    first = math.min(first, a.row)
  end

  return { first = first, last = last, annotations = decl.annotations }
end

---The smallest field, method or type that holds a row.
---@param scan java-tools.java.File
---@param starts integer[]
---@param row integer 0-based
---@return { first: integer, last: integer, annotations: java-tools.java.Annotation[] }|nil
function M.declaration_at(scan, starts, row)
  local best

  local function consider(s)
    if row >= s.first and row <= s.last and (not best or s.last - s.first < best.last - best.first) then
      best = s
    end
  end

  for _, t in ipairs(scan.all_types) do
    consider(span(t, (scanner.rc(starts, t.e))))

    for _, m in ipairs(t.methods) do
      consider(span(m, m.body_e and (scanner.rc(starts, m.body_e)) or m.row))
    end

    for _, field in ipairs(t.fields) do
      consider(span(field, field.row))
    end
  end

  return best
end

---Adds `value` to the annotation written on `line`, or nil when the line holds another shape.
---@param line string
---@param name string
---@param value string
---@return string|nil
local function merged(line, name, value)
  local head, inner, tail = line:match('^(.-@' .. name .. '%s*%()(.-)(%).*)$')

  if not head then
    return nil
  end

  local list = inner:match('^%s*{(.*)}%s*$') or inner

  if list:find('"' .. util.pesc(value) .. '"', 1, true) then
    return line
  end

  if not list:match('^%s*".*"%s*$') then
    return nil
  end

  return ('%s{%s, "%s"}%s'):format(head, list, value, tail)
end

---@param row integer
---@param text string
---@param replace? boolean Replace the line at `row`, else insert before it.
---@return lsp.TextEdit
local function line_edit(row, text, replace)
  return {
    range = { start = { line = row, character = 0 }, ['end'] = { line = row + (replace and 1 or 0), character = 0 } },
    newText = text .. '\n',
  }
end

---The text edits that apply a suppression to the finding's line.
---@param lines string[]
---@param decl { first: integer, last: integer, annotations: java-tools.java.Annotation[] }|nil
---@param row integer
---@param option java-tools.analysis.Suppression
---@return lsp.TextEdit[]|nil
function M.edits(lines, decl, row, option)
  local indent = (lines[row + 1] or ''):match('^%s*')

  if option.kind == 'comment' then
    return { line_edit(row, indent .. '// CHECKSTYLE:OFF'), line_edit(row + 1, indent .. '// CHECKSTYLE:ON') }
  end

  if not decl then
    return nil
  end

  local edits = {}

  for _, a in ipairs(decl.annotations) do
    if a.name == option.name then
      local line = merged(lines[a.row + 1], option.name, option.value)

      return line and { line_edit(a.row, line, true) } or nil
    end
  end

  indent = (lines[decl.first + 1] or ''):match('^%s*')
  table.insert(edits, line_edit(decl.first, ('%s@%s("%s")'):format(indent, option.name, option.value)))

  if option.import then
    vim.list_extend(edits, imports.edits(lines, { option.import }))
  end

  return edits
end

---What to offer on a Checkstyle finding whose configuration can't silence it yet: to
---allow annotations in the configuration, or why that can't be done.
---@param root string
---@param f java-tools.analysis.Finding
---@return lsp.CodeAction[]
function M.checkstyle_actions(root, f)
  if f.tool ~= 'checkstyle' then
    return {}
  end

  local state = checkstyle.state(root)

  if state.kind == 'allow' then
    return {
      {
        title = ('Allow @SuppressWarnings in %s'):format(vim.fs.basename(state.path)),
        kind = 'quickfix',
        command = { title = 'allow', command = M.ALLOW_COMMAND, arguments = { state.path } },
      },
    }
  end

  if state.kind == 'builtin' or state.kind == 'missing' then
    return {
      {
        title = 'Why Checkstyle findings cannot be suppressed here',
        kind = 'quickfix',
        command = { title = 'explain', command = M.EXPLAIN_COMMAND, arguments = { checkstyle.explain(state) } },
      },
    }
  end

  return {}
end

---The suppress and docs actions of one finding.
---@param ctx java-tools.server.Ctx
---@param uri string
---@param f java-tools.analysis.Finding
---@return lsp.CodeAction[]
function M.actions_for(ctx, uri, f)
  local actions = {}
  local option = M.option(ctx.root, f)
  local decl = option and M.declaration_at(ctx.scan, ctx.starts, f.row)
  local edits = option and M.edits(ctx.lines, decl, f.row, option)

  if edits then
    table.insert(actions, {
      title = ('Suppress %s %s'):format(f.tool, f.code),
      kind = 'quickfix',
      edit = { changes = { [uri] = edits } },
    })
  end

  vim.list_extend(actions, M.checkstyle_actions(ctx.root, f))

  if f.url then
    table.insert(actions, {
      title = ('Open docs for %s %s'):format(f.tool, f.code),
      kind = 'quickfix',
      command = { title = 'docs', command = M.DOCS_COMMAND, arguments = { f.url } },
    })
  end

  return actions
end

---Code actions for the findings on a range of the buffer: suppress each one, and open its docs.
---@param ctx java-tools.server.Ctx
---@param range lsp.Range
---@return lsp.CodeAction[]
function M.code_actions(ctx, range)
  local actions = {}
  local seen = {}
  local uri = vim.uri_from_bufnr(ctx.buf)

  for row = range.start.line, range['end'].line do
    for _, f in ipairs(store.at(vim.fs.normalize(ctx.path), row)) do
      local key = f.tool .. f.code .. f.row

      if not seen[key] then
        seen[key] = true
        vim.list_extend(actions, M.actions_for(ctx, uri, f))
      end
    end
  end

  return actions
end

return M
