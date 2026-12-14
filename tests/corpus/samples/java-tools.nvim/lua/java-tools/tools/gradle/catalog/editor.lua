---@mod java-tools.tools.gradle.catalog.editor catalog accessors in build scripts
---
---@brief [[
---Completion, hover, go to definition and diagnostics for the accessors of a version catalog
---in a build script.
---@brief ]]

local complete = require('java-tools.tools.maven.complete')
local models = require('java-tools.tools.gradle.catalog.model')
local util = require('java-tools.core.util')

local M = {}

local KIND = vim.lsp.protocol.CompletionItemKind

-- Characters that may come right before an accessor: not a word, a path or a URL.
local BEFORE = '[%s%(,={%$%[]'

---Accessors written in a script line, with their byte columns.
---@param line string
---@param names string[] catalog names
---@return { text: string, s: integer, e: integer }[] s is 0-based, e is the column after the accessor
local function accessors_in(line, names)
  local out = {}
  local code = line:gsub('//.*$', '')

  for _, name in ipairs(names) do
    local from = 1

    while true do
      local s, e = code:find(name .. '[%w_%.]*', from)

      if not s then
        break
      end

      local text = code:sub(s, e):gsub('%.+$', '')
      local before = s == 1 and ' ' or code:sub(s - 1, s - 1)

      if vim.startswith(text, name .. '.') and before:match(BEFORE) then
        table.insert(out, { text = text, s = s - 1, e = s - 1 + #text })
      end

      from = e + 1
    end
  end

  return out
end

---The accessor under the cursor.
---@param ctx java-tools.server.Ctx
---@param names string[]
---@return string|nil
local function accessor_at(ctx, names)
  for _, a in ipairs(accessors_in(ctx.line, names)) do
    if ctx.col >= a.s and ctx.col <= a.e then
      return a.text
    end
  end
end

---Whether a file is a build script that can use catalog accessors.
---@param path string
---@return boolean
local function is_script(path)
  return vim.fs.basename(path):match('%.gradle%.?k?t?s?$') ~= nil
end

---Completion after `libs.` or the name of another catalog: every accessor it generates.
---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.completion(ctx)
  local name, typed = ctx.before:match('([%w_]+)%.([%w_%.]*)$')
  local pre = typed and ctx.before:sub(1, #ctx.before - #typed - #name - 1)

  if not typed or not (pre == '' or pre:sub(-1):match(BEFORE)) then
    return nil
  end

  local set = models.read(ctx.root)
  local model = set and set.models[name]

  if not model then
    return nil
  end

  local kinds = { library = KIND.Module, bundle = KIND.Folder, plugin = KIND.Property, version = KIND.Value }
  local out = {}

  for _, kind in ipairs { 'library', 'bundle', 'plugin', 'version' } do
    local labels = {}

    for _, e in ipairs(model.entries) do
      if e.kind == kind then
        table.insert(labels, { label = e.accessor:sub(#name + 2), detail = e.detail, sort = kind .. e.accessor })
      end
    end

    vim.list_extend(out, complete.items(ctx, ctx.col - #typed, labels, kinds[kind]))
  end

  return out
end

---The entry under the cursor of a build script, if it names one.
---@param ctx java-tools.server.Ctx
---@return java-tools.catalog.Entry|nil
local function entry_at(ctx)
  local set = is_script(ctx.path) and models.read(ctx.root)
  local text = set and accessor_at(ctx, models.names_of(set))

  return text and (models.resolve(set, text))
end

---Where an accessor is defined in its catalog.
---@param ctx java-tools.server.Ctx
---@return lsp.Location[]|nil
function M.definition(ctx)
  local entry = entry_at(ctx)

  if not entry then
    return nil
  end

  return {
    {
      uri = vim.uri_from_fname(entry.model.path),
      range = {
        start = { line = entry.row, character = 0 },
        ['end'] = { line = entry.row, character = #(entry.model.lines[entry.row + 1] or '') },
      },
    },
  }
end

---Markdown about the accessor under the cursor: what it points at and its version.
---@param ctx java-tools.server.Ctx
---@return string|nil
function M.hover(ctx)
  local entry = entry_at(ctx)

  if not entry then
    return nil
  end

  local lines = {
    ('**%s**'):format(entry.detail),
    '',
    ('`%s` is the %s `%s` in %s'):format(entry.accessor, entry.kind, entry.key, vim.fs.basename(entry.model.path)),
  }

  for _, member in ipairs(entry.members or {}) do
    table.insert(lines, '- `' .. member .. '`')
  end

  return table.concat(lines, '\n')
end

---An error on each accessor that matches no alias of its catalog.
---@param ctx java-tools.server.Ctx
---@return lsp.Diagnostic[]
function M.diagnostics(ctx)
  local set = is_script(ctx.path) and models.read(ctx.root)
  local out = {}

  if not set then
    return out
  end

  local names = models.names_of(set)

  for i, line in ipairs(ctx.lines) do
    for _, a in ipairs(accessors_in(line, names)) do
      local entry, partial = models.resolve(set, a.text)

      if not entry and not partial then
        local model = set.models[a.text:match('^[^.]+')]

        table.insert(out, {
          range = { start = util.to_lsp(line, i - 1, a.s), ['end'] = util.to_lsp(line, i - 1, a.e) },
          severity = vim.lsp.protocol.DiagnosticSeverity.Error,
          source = 'java-tools',
          code = 'unknown-catalog-accessor',
          message = ('%s matches no alias in %s'):format(a.text, vim.fs.basename(model.path)),
        })
      end
    end
  end

  return out
end

return M
