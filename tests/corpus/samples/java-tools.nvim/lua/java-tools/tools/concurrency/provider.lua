---@mod java-tools.tools.concurrency.provider concurrency language features
---
---@brief [[
---Diagnostics and quick fixes for modern asynchronous Java, hover on its APIs, and
---completion for the structured concurrency API, all judged by the project's Java.
---The rules live in `rules/`, each answering with problems in file offsets.
---
---A buffer is only analysed when its text mentions one of the APIs the rules know.
---Results are cached per buffer for a change of the text, the index and the build files.
---@brief ]]

local analysis = require('java-tools.tools.concurrency.analysis')
local lsputil = require('java-tools.java.lsputil')

local M = {}

local RULES = { 'structured', 'migrate', 'virtual', 'executors', 'futures', 'spring', 'reactor' }

-- Text a file must have for any rule to apply.
local TRIGGERS = {
  'StructuredTaskScope',
  'ScopedValue',
  'Executors',
  'CompletableFuture',
  'Async',
  'SpringBootApplication',
  'Mono',
  'Flux',
  'synchronized',
  'ThreadLocal',
  'thenApply',
}

---@param text string
---@return boolean
local function relevant(text)
  for _, word in ipairs(TRIGGERS) do
    if text:find(word, 1, true) then
      return true
    end
  end

  return false
end

---@param ctx java-tools.server.Ctx
---@return boolean
local function applies(ctx)
  return ctx.filetype == 'java' and relevant(ctx.text)
end

local cache = require('java-tools.core.server').track {} ---@type table<integer, { key: string, value: table[] }>

---Part of the cache key that changes with project-wide facts the rules read.
---@param ctx java-tools.server.Ctx
---@return string
local function project_key(ctx)
  local key = require('java-tools.core.project').get(ctx.root).stamp

  if ctx.text:find('@Async', 1, true) or ctx.text:find('Mono', 1, true) or ctx.text:find('Flux', 1, true) then
    key = key .. ':' .. require('java-tools.java.index').get(ctx.root).generation
  end

  if ctx.text:find('SpringBootApplication', 1, true) then
    local target = require('java-tools.tools.concurrency.settings').read(ctx.root).target
    key = key .. ':' .. tostring(target and require('java-tools.core.util').mtime(target))
  end

  return key
end

---Edits of one fix as LSP text edits by file URI.
---@param ctx java-tools.server.Ctx
---@param fix { title: string, edits: table[] }
---@return table<string, lsp.TextEdit[]>
local function changes_of(ctx, fix)
  local util = require('java-tools.core.util')
  local scanner = require('java-tools.java.scanner')
  local files = { [ctx.path] = { starts = scanner.line_starts(ctx.text), lines = ctx.lines } }
  local changes = {}

  local function file(path)
    if not files[path] then
      local text = util.file_text(path) or ''
      files[path] = { starts = scanner.line_starts(text), lines = vim.split(text, '\n') }
    end

    return files[path]
  end

  for _, edit in ipairs(fix.edits) do
    local path = edit.path or ctx.path
    local uri = vim.uri_from_fname(path)
    changes[uri] = changes[uri] or {}

    if edit.raw then
      table.insert(changes[uri], edit.raw)
    else
      local f = file(path)
      table.insert(changes[uri], { range = lsputil.range(f.starts, f.lines, edit.s, edit.e), newText = edit.text })
    end
  end

  return changes
end

---Problems of the buffer with LSP ranges and edits.
---@param ctx java-tools.server.Ctx
---@return { range: lsp.Range, severity: integer, message: string, code: string, fix?: table }[]
local function problems(ctx)
  local key = vim.b[ctx.buf].changedtick .. ':' .. project_key(ctx)
  local hit = cache[ctx.buf]

  if hit and hit.key == key then
    return hit.value
  end

  local file = analysis.new(ctx)
  local starts = file.starts
  local out = {}

  for _, name in ipairs(RULES) do
    for _, p in ipairs(require('java-tools.tools.concurrency.rules.' .. name).check(file)) do
      out[#out + 1] = {
        range = lsputil.range(starts, ctx.lines, p.s, p.e + 1),
        severity = p.severity,
        message = p.message,
        code = p.code,
        fix = p.fix and { title = p.fix.title, edit = { changes = changes_of(ctx, p.fix) } } or nil,
      }
    end
  end

  cache[ctx.buf] = { key = key, value = out }

  return out
end

---@param ctx java-tools.server.Ctx
---@return lsp.Diagnostic[]|nil
function M.diagnostics(ctx)
  if not applies(ctx) then
    return nil
  end

  local out = {}

  for _, p in ipairs(problems(ctx)) do
    out[#out + 1] =
      { range = p.range, severity = p.severity, message = p.message, code = p.code, source = 'concurrency' }
  end

  return out
end

---@param ctx java-tools.server.Ctx
---@param range lsp.Range
---@return lsp.CodeAction[]|nil
function M.code_actions(ctx, range)
  if not applies(ctx) then
    return nil
  end

  local out = {}

  for _, p in ipairs(problems(ctx)) do
    if p.fix and lsputil.overlaps(p.range, range) then
      out[#out + 1] = {
        title = p.fix.title,
        kind = 'quickfix',
        isPreferred = true,
        diagnostics = {
          { range = p.range, severity = p.severity, message = p.message, code = p.code, source = 'concurrency' },
        },
        edit = p.fix.edit,
      }
    end
  end

  return out
end

---The API name at the cursor, when its owner makes it the one the docs mean.
---@param ctx java-tools.server.Ctx
---@return string|nil
local function word_at(ctx)
  local line, col = ctx.line, ctx.col
  local from = col
  local to = col

  while from > 0 and line:sub(from, from):match('[%w_]') do
    from = from - 1
  end

  while to < #line and line:sub(to + 1, to + 1):match('[%w_]') do
    to = to + 1
  end

  local word = line:sub(from + 1, to)
  local entry = word ~= '' and require('java-tools.tools.concurrency.docs').ENTRIES[word]

  if not entry then
    return nil
  end

  local before = line:sub(1, from)

  if entry.annotation and not before:match('@$') then
    return nil
  end

  if entry.owner and not before:match(entry.owner .. '%.$') then
    return nil
  end

  return word
end

---@param ctx java-tools.server.Ctx
---@return string|nil
function M.hover(ctx)
  if ctx.filetype ~= 'java' or not ctx.line or not relevant(ctx.text) then
    return nil
  end

  local word = word_at(ctx)

  if not word then
    return nil
  end

  local major = require('java-tools.core.version').java(require('java-tools.core.project').get(ctx.root).java_version)

  return require('java-tools.tools.concurrency.docs').hover(word, major)
end

---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.completion(ctx)
  if ctx.filetype ~= 'java' or not ctx.before or not ctx.text:find('StructuredTaskScope', 1, true) then
    return nil
  end

  return require('java-tools.tools.concurrency.completion').items(ctx)
end

return M
