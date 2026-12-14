---@mod java-tools.tools.spring.spel.complete completion and hover
---
---@brief [[
---What fits at the cursor of an expression: `#variables` after `#`, beans after `@`,
---types in `T(...)`, property keys in `${...}`, values a context knows inside string
---arguments (like role names in hasRole('...')), and otherwise the functions and
---properties of the root object.
---@brief ]]

local lexer = require('java-tools.tools.spring.spel.lexer')
local scope_mod = require('java-tools.tools.spring.spel.scope')
local util = require('java-tools.core.util')

local M = {}

local kinds = vim.lsp.protocol.CompletionItemKind

---@class java-tools.spel.Item
---@field label string
---@field kind? integer
---@field detail? string
---@field doc? string
---@field insert? string

-- Types people reach for in T(...).
local COMMON_TYPES = {
  'java.lang.Math',
  'java.lang.Integer',
  'java.lang.Long',
  'java.lang.String',
  'java.lang.System',
  'java.time.Duration',
  'java.time.Instant',
  'java.time.LocalDate',
  'java.time.LocalDateTime',
  'java.time.ZonedDateTime',
  'java.util.UUID',
  'java.util.Objects',
  'org.springframework.util.StringUtils',
}

---The keys set in the project's application*.properties files, kept until one could have changed.
---@param root string
---@return string[]
local function file_keys(root)
  return require('java-tools.core.watch').memo(root, 'spel.property-keys', function()
    local keys, files = {}, {}

    for _, dir in ipairs(require('java-tools.core.project').source_dirs(root, 'resources')) do
      for _, file in ipairs(require('java-tools.core.util').glob(dir, 'application*.properties')) do
        files[#files + 1] = vim.fs.normalize(file)

        for line in (util.file_text(file) or ''):gmatch('[^\n]+') do
          local k = line:match('^%s*([%w%.%-_%[%]]+)%s*[=:]')

          if k then
            keys[#keys + 1] = k
          end
        end
      end
    end

    return keys, files
  end)
end

---Keys a `${...}` placeholder can name: your @ConfigurationProperties and the keys
---set in the project's application*.properties files.
---@param root string
---@param model java-tools.index.Model
---@return string[]
function M.property_keys(root, model)
  local keys, seen = {}, {}

  local function add(k)
    if not seen[k] then
      seen[k] = true
      keys[#keys + 1] = k
    end
  end

  for _, cp in ipairs(model.config_props or {}) do
    for _, k in ipairs(cp.keys) do
      add(k.key)
    end
  end

  for _, k in ipairs(file_keys(root)) do
    add(k)
  end

  table.sort(keys)

  return keys
end

local function items_from(map, kind, prefix, detail)
  local out = {}

  for name, doc in pairs(map) do
    if vim.startswith(name, prefix) then
      out[#out + 1] = { label = name, kind = kind, doc = type(doc) == 'string' and doc or doc.doc, detail = detail }
    end
  end

  table.sort(out, function(a, b)
    return a.label < b.label
  end)

  return out
end

---Completion at an offset of a site's text.
---@param site java-tools.spel.Site
---@param off integer Offset in the site text.
---@param seg java-tools.spel.Segment|nil The expression part the cursor is in.
---@param model java-tools.index.Model
---@param root string
---@return java-tools.spel.Item[], integer word_start Offset in the site text.
function M.complete(site, off, seg, model, root)
  local before = site.text:sub(1, off - 1)

  -- Property keys in ${...}, in or out of an expression.
  local key_prefix = before:match('%${([%w%.%-_]*)$')

  if key_prefix and site.mode ~= 'plain' then
    local out = {}

    for _, k in ipairs(M.property_keys(root, model)) do
      if vim.startswith(k, key_prefix) then
        out[#out + 1] = { label = k, kind = kinds.Property }
      end
    end

    return out, off - #key_prefix
  end

  if site.mode == 'plain' then
    local prefix = before
    local values = site.context.complete_string and site.context.complete_string(site, model, nil, prefix) or {}
    return vim.tbl_map(function(v)
      return { label = v.label, kind = kinds.Value, doc = v.doc }
    end, values), 1
  end

  if not seg then
    return {}, off
  end

  local expr = before:sub(seg.s)
  local scope = site.context.scope(site, model)

  -- Inside a string argument of a root call, like hasRole('AD|').
  local toks = lexer.tokenize(expr)
  local last = toks[#toks]

  if last and last.t == 'str' and last.open then
    local fn = expr:sub(1, last.s - 1):match('([%w_]+)%s*%([^()]*$')
    local prefix = last.v
    local values = site.context.complete_string and site.context.complete_string(site, model, fn, prefix) or {}

    return vim.tbl_map(function(v)
      return { label = v.label, kind = kinds.Value, doc = v.doc }
    end, values),
      off - #prefix
  end

  local var = expr:match('#([%w_]*)$')

  if var then
    return items_from(scope_mod.variables(scope, site), kinds.Variable, var), off - #var
  end

  local bean = expr:match('[@&]([%w_]*)$')

  if bean then
    local out = {}

    for _, b in ipairs(model.beans or {}) do
      if vim.startswith(b.name, bean) then
        out[#out + 1] = { label = b.name, kind = kinds.Module, detail = b.type }
      end
    end

    return out, off - #bean
  end

  local type_prefix = expr:match('T%(%s*([%w_.]*)$')

  if type_prefix then
    local out = {}

    for _, t in ipairs(COMMON_TYPES) do
      if t:find(type_prefix, 1, true) then
        out[#out + 1] = { label = t, kind = kinds.Class }
      end
    end

    for name, list in pairs(model.types or {}) do
      if vim.startswith(name, type_prefix) and list[1] then
        out[#out + 1] = { label = list[1].type.qualified, kind = kinds.Class }
      end
    end

    return out, off - #type_prefix
  end

  -- #root is the context's root object, so it has the properties offered bare.
  local root_prop = expr:match('#root%s*%??%.%s*([%w_]*)$')

  if root_prop then
    return items_from(scope.properties, kinds.Property, root_prop), off - #root_prop
  end

  -- After `.` or `?.` the target's type isn't known here.
  if expr:match('[%.%?]%s*[%w_]*$') and not expr:match('%.%.') then
    return {}, off
  end

  local word = expr:match('([%w_]*)$') or ''
  local out = {}

  for name, fn in pairs(scope.functions) do
    if vim.startswith(name, word) then
      out[#out + 1] = {
        label = name,
        kind = kinds.Function,
        detail = fn.signature,
        doc = fn.doc,
        insert = (fn.max == 0) and (name .. '()') or (name .. '('),
      }
    end
  end

  vim.list_extend(out, items_from(scope.properties, kinds.Property, word))

  if scope.bare_beans then
    for _, b in ipairs(model.beans or {}) do
      if vim.startswith(b.name, word) then
        out[#out + 1] = { label = b.name, kind = kinds.Module, detail = b.type }
      end
    end
  end

  return out, off - #word
end

---Markdown about the name under an offset of a site's text.
---@param site java-tools.spel.Site
---@param off integer
---@param seg java-tools.spel.Segment|nil
---@param model java-tools.index.Model
---@return string|nil
function M.hover(site, off, seg, model)
  if not seg then
    return nil
  end

  local text = site.text
  local s, e = off, off - 1

  while s > seg.s and text:sub(s - 1, s - 1):match('[%w_]') do
    s = s - 1
  end

  while e < seg.e and text:sub(e + 1, e + 1):match('[%w_]') do
    e = e + 1
  end

  local word = text:sub(s, e)

  if word == '' then
    return nil
  end

  local scope = site.context.scope(site, model)
  local sigil = text:sub(s - 1, s - 1)

  if sigil == '#' then
    local doc = scope_mod.variables(scope, site)[word] or (scope.unavailable or {})[word]
    return doc and ('**#%s**\n\n%s'):format(word, doc) or nil
  elseif sigil == '@' or sigil == '&' then
    for _, b in ipairs(model.beans or {}) do
      if b.name == word then
        return ('**@%s** bean of type `%s`'):format(word, b.type)
      end
    end

    return nil
  end

  local fn = scope.functions[word]

  if fn then
    return ('**%s**\n\n%s'):format(fn.signature or word, fn.doc)
  end

  local prop = scope.properties[word]

  return prop and ('**%s**\n\n%s'):format(word, prop) or nil
end

return M
