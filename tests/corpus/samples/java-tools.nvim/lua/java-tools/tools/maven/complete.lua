---@mod java-tools.tools.maven.complete build file completion and hints
---
---@brief [[
---Completion of groupId, artifactId and version from Maven Central in pom.xml, the
---completion and version hints pieces the Gradle build files share, hints on pom
---versions with a newer release, and a code action to upgrade one.
---
---It never waits on the network: it answers from the cache and fetches in the
---background, and the next keystroke or the next diagnostics pass gets the result.
---@brief ]]

local central = require('java-tools.tools.maven.central')
local pom = require('java-tools.tools.maven.pom')

local M = {}

local KIND = vim.lsp.protocol.CompletionItemKind

---Asks the client to complete again once background data arrives.
function M.retrigger()
  vim.schedule(function()
    local mode = vim.api.nvim_get_mode().mode

    if mode:sub(1, 1) == 'i' then
      local ok, cmp = pcall(require, 'cmp')

      if ok and cmp.visible and cmp.complete then
        cmp.complete()
        return
      end

      local ok2, blink = pcall(require, 'blink.cmp')

      if ok2 and blink.show then
        blink.show()
      end
    end
  end)
end

---@param ctx java-tools.server.Ctx
---@param start_col integer 0-based byte column where the replaced word starts
---@param labels { label: string, detail?: string, sort?: string }[]
---@param kind integer
---@return lsp.CompletionItem[]
function M.items(ctx, start_col, labels, kind)
  local util = require('java-tools.core.util')
  local range = {
    start = util.to_lsp(ctx.line, ctx.row, start_col),
    ['end'] = util.to_lsp(ctx.line, ctx.row, ctx.col),
  }
  local out = {}

  for i, l in ipairs(labels) do
    table.insert(out, {
      label = l.label,
      kind = kind,
      detail = l.detail,
      sortText = l.sort or ('%05d'):format(i),
      filterText = l.label,
      textEdit = { range = range, newText = l.label },
    })
  end

  return out
end

---The open element the cursor is in, in XML: its name and the text typed so far.
---@param before_text string all text before the cursor
---@return string|nil tag, string prefix
local function xml_context(before_text)
  local tag, prefix = before_text:match('<([%w.-]+)>([^<>]*)$')
  return tag, prefix or ''
end

---Siblings of the element at the cursor: text of the enclosing <dependency> or <plugin>.
---@param text string whole buffer
---@param offset integer byte offset of the cursor
---@return string block
local function enclosing_block(text, offset)
  local before = text:sub(1, offset)
  local after = text:sub(offset + 1)
  local open = 0

  for _, tag in ipairs { 'dependency', 'plugin', 'parent', 'extension' } do
    local s = before:match('.*()<' .. tag .. '>')

    if s and s > open then
      open = s
    end
  end

  local close = after:find('</[%w]+>%s*\n%s*</') or #after

  return text:sub(open, offset + close)
end

---@param ctx java-tools.server.Ctx
---@return integer
local function cursor_offset(ctx)
  local offset = 0

  for i = 1, ctx.row do
    offset = offset + #ctx.lines[i] + 1
  end

  return offset + ctx.col
end

---Completion in pom.xml.
---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.pom(ctx)
  local offset = cursor_offset(ctx)
  local tag, prefix = xml_context(ctx.text:sub(1, offset))

  if tag ~= 'groupId' and tag ~= 'artifactId' and tag ~= 'version' then
    return nil
  end

  local start_col = ctx.col - #prefix
  local block = enclosing_block(ctx.text, offset)
  local g = block:match('<groupId>%s*([^<%s]+)%s*</groupId>')
  local a = block:match('<artifactId>%s*([^<%s]+)%s*</artifactId>')

  if tag == 'groupId' then
    if #prefix < 2 then
      return nil
    end

    local res = central.peek_search('g:' .. prefix .. '*', { rows = 100 }, M.retrigger)

    if not res then
      return {}
    end

    local groups, seen = {}, {}

    for _, r in ipairs(res) do
      if not seen[r.g] then
        seen[r.g] = true
        table.insert(groups, { label = r.g })
      end
    end

    return M.items(ctx, start_col, groups, KIND.Module)
  elseif tag == 'artifactId' then
    local res

    if g then
      res = central.peek_search('g:' .. g, { rows = 200 }, M.retrigger)
    elseif #prefix >= 2 then
      res = central.peek_search(prefix, { rows = 60 }, M.retrigger)
    end

    if not res then
      return {}
    end

    local out = {}

    for _, r in ipairs(res) do
      table.insert(out, { label = r.a, detail = r.g .. ':' .. r.a .. ':' .. (r.v or '') })
    end

    return M.items(ctx, start_col, out, KIND.Module)
  else
    if not (g and a) then
      return nil
    end

    return M.versions(ctx, g, a, start_col)
  end
end

---Completion of the `group:artifact:version` text typed so far. Gradle build scripts
---and version catalogs use it for their dependency strings.
---@param ctx java-tools.server.Ctx
---@param coord string the text between the quote and the cursor
---@param opts? { module?: boolean } module: stop after the artifact, there is no version part
---@return lsp.CompletionItem[]
function M.coordinates(ctx, coord, opts)
  local parts = vim.split(coord, ':', { plain = true })
  local seg_start = ctx.col - #parts[#parts]

  if #parts == 1 then
    if #coord < 2 then
      return {}
    end

    local res = central.peek_search(coord, { rows = 40 }, M.retrigger)
    local out = {}

    for _, r in ipairs(res or {}) do
      table.insert(out, { label = r.g .. ':' .. r.a, detail = r.v })
    end

    return M.items(ctx, ctx.col - #coord, out, KIND.Module)
  elseif #parts == 2 then
    local res = central.peek_search('g:' .. parts[1], { rows = 200 }, M.retrigger)
    local out = {}

    for _, r in ipairs(res or {}) do
      table.insert(out, { label = r.a, detail = r.v })
    end

    return M.items(ctx, seg_start, out, KIND.Module)
  elseif opts and opts.module then
    return {}
  end

  return M.versions(ctx, parts[1], parts[2], seg_start)
end

---Completion of the versions an artifact has had, newest first.
---@param ctx java-tools.server.Ctx
---@param g string
---@param a string
---@param start_col integer where the typed version starts
---@param repo? string repository base url
---@return lsp.CompletionItem[]
function M.versions(ctx, g, a, start_col, repo)
  local versions = central.peek_versions(g, a, M.retrigger, repo)
  local latest = versions and central.latest_stable(versions)
  local out = {}

  for _, v in ipairs(versions or {}) do
    table.insert(out, { label = v, detail = v == latest and 'latest' or nil })
  end

  return M.items(ctx, start_col, out, KIND.Value)
end

---@class java-tools.HintSite
---@field g string
---@field a string
---@field current string
---@field range lsp.Range where the hint shows, in the buffer
---@field label? string what the message names, `g:a` by default
---@field repo? string repository the versions come from
---@field target? { uri: string, range: lsp.Range } where an upgrade writes, the hint range by default

---The hint for a version with a newer stable release, from cached versions only.
---Missing ones are fetched in the background and `again` runs when they arrive.
---@param site java-tools.HintSite
---@param again fun()
---@return lsp.Diagnostic|nil
function M.hint(site, again)
  local versions = central.peek_versions(site.g, site.a, again, site.repo)
  local latest = versions and central.latest_stable(versions, site.current)

  if not (latest and require('java-tools.core.version').compare(latest, site.current) > 0) then
    return nil
  end

  return {
    range = site.range,
    severity = vim.lsp.protocol.DiagnosticSeverity.Hint,
    source = 'java-tools',
    code = 'outdated',
    message = ('%s %s is available'):format(site.label or (site.g .. ':' .. site.a), latest),
    data = { latest = latest, g = site.g, a = site.a, target = site.target },
  }
end

---A function that diagnoses a buffer again shortly after background data arrives.
---Calls in a burst collapse into one pass.
---@param buf integer
---@return fun()
function M.rediagnose(buf)
  local pending = false

  return function()
    if not pending then
      pending = true
      vim.defer_fn(function()
        require('java-tools.core.server').diagnose(buf)
      end, 200)
    end
  end
end

---The edit that writes the version of a diagnostic's `data.latest` where the version lives:
---the `target` it names, or the diagnostic's own range.
---@param ctx java-tools.server.Ctx
---@param d lsp.Diagnostic
---@return lsp.WorkspaceEdit
function M.bump_edit(ctx, d)
  local target = d.data.target or { uri = vim.uri_from_bufnr(ctx.buf), range = d.range }

  return { changes = { [target.uri] = { { range = target.range, newText = d.data.latest } } } }
end

---Code actions that upgrade the outdated versions the range touches.
---@param ctx java-tools.server.Ctx
---@param range lsp.Range
---@param hints lsp.Diagnostic[]
---@return lsp.CodeAction[]
function M.hint_actions(ctx, range, hints)
  local out = {}

  for _, d in ipairs(hints) do
    if d.range.start.line <= range['end'].line and d.range['end'].line >= range.start.line then
      table.insert(out, {
        title = ('Upgrade %s to %s'):format(d.data.a, d.data.latest),
        kind = 'quickfix',
        diagnostics = { d },
        edit = M.bump_edit(ctx, d),
      })
    end
  end

  return out
end

---Hints on versions with a newer stable release in a pom.xml. Uses cached versions,
---fetching missing ones in the background and diagnosing again when they arrive.
---@param ctx java-tools.server.Ctx
---@return lsp.Diagnostic[]
function M.pom_hints(ctx)
  local info = pom.read(ctx.text)
  local util = require('java-tools.core.util')
  local again = M.rediagnose(ctx.buf)
  local out = {}

  for _, d in ipairs(vim.list_extend(vim.list_extend({}, info.deps), info.plugins)) do
    local vnode = pom.child(d.node, 'version')
    local current = vnode and pom.resolve(info, vnode.text)

    -- Literal versions only: a ${property} is upgraded through `:Java maven upgrade`.
    if vnode and vnode.text_s and current and not (vnode.text or ''):find('${', 1, true) and d.g ~= '' then
      local row, col = util.offset_to_pos(ctx.text, vnode.text_s)
      local erow, ecol = util.offset_to_pos(ctx.text, vnode.text_e + 1)
      local hint = M.hint({
        g = d.g,
        a = d.a,
        current = current,
        range = {
          start = util.to_lsp(ctx.lines[row + 1], row, col),
          ['end'] = util.to_lsp(ctx.lines[erow + 1], erow, ecol),
        },
      }, again)

      if hint then
        table.insert(out, hint)
      end
    end
  end

  return out
end

---Code actions for outdated-version hints under the cursor.
---@param ctx java-tools.server.Ctx
---@param range lsp.Range
---@return lsp.CodeAction[]
function M.pom_actions(ctx, range)
  return M.hint_actions(ctx, range, M.pom_hints(ctx))
end

return M
