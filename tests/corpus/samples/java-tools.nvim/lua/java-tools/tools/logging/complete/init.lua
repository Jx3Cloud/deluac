---@mod java-tools.tools.logging.complete logback and log4j2 completion
---
---@brief [[
---Completion and hover in logback.xml, logback-spring.xml and log4j2*.xml. A static
---table and a short scan back from the cursor decide what fits: child elements of
---the open tag, appender, encoder, policy and filter classes, levels, logger names
---from the project's packages, and pattern conversion words with a line of doc each.
---@brief ]]

local data = require('java-tools.tools.logging.complete.data')

local M = {
  LOGBACK_CHILDREN = data.LOGBACK_CHILDREN,
  SNIPPETS = data.SNIPPETS,
  CLASSES = data.CLASSES,
  LEVELS = data.LEVELS,
  ON_MATCH = data.ON_MATCH,
  CONVERSIONS = data.CONVERSIONS,
}

local KIND = vim.lsp.protocol.CompletionItemKind

local CONVERSION_DOC = {}

for _, c in ipairs(M.CONVERSIONS) do
  CONVERSION_DOC[c[1]] = c[2]
end

local CLASS_DOC = {}

for _, list in pairs(M.CLASSES) do
  for _, c in ipairs(list) do
    CLASS_DOC[c[1]] = c[2]
  end
end

---Whether a file name is a logging config.
---@param path string
---@return 'logback'|'log4j2'|nil
function M.kind(path)
  local name = vim.fs.basename(path)

  if name:match('^logback.*%.xml$') then
    return 'logback'
  elseif name:match('^log4j2.*%.xml$') then
    return 'log4j2'
  end
end

---The stack of open elements before the end of `text`.
---@param text string
---@return string[]
function M.open_elements(text)
  local stack = {}
  -- Drop comments and CDATA so tags inside them don't count.
  text = text:gsub('<!%-%-.-%-%->', ''):gsub('<!%[CDATA%[.-%]%]>', '')

  for slash, name, rest in text:gmatch('<(/?)([%w:_%-]+)([^<>]*)>') do
    if slash == '/' then
      for i = #stack, 1, -1 do
        if stack[i] == name then
          for _ = i, #stack do
            table.remove(stack)
          end

          break
        end
      end
    elseif not rest:match('/%s*$') then
      table.insert(stack, name)
    end
  end

  return stack
end

---What the cursor is on.
---@param before string Text from the start of the buffer up to the cursor.
---@return { kind: string, element?: string, attr?: string, parent?: string, prefix: string }
function M.context(before)
  -- Inside an attribute value: <tag ... attr="prefix
  local tag_open = before:match('.*()<')
  local tail = tag_open and before:sub(tag_open) or ''

  if tail ~= '' and not tail:find('>', 1, true) then
    local element = tail:match('^<([%w:_%-]+)')
    local attr, prefix = tail:match('([%w:_%-]+)%s*=%s*["\']([^"\']*)$')

    if attr and prefix:match('%%[-%.%d]*X{[%w_.%-]*$') then
      return { kind = 'mdc', prefix = prefix:match('X{([%w_.%-]*)$') }
    elseif attr then
      return { kind = 'attr', element = element, attr = attr, prefix = prefix }
    end

    local name = tail:match('^<([%w:_%-]*)$')

    if name then
      local stack = M.open_elements(before:sub(1, tag_open - 1))
      return { kind = 'element', parent = stack[#stack] or '', prefix = name }
    end

    return { kind = 'none', prefix = '' }
  end

  local stack = M.open_elements(before)
  local current = stack[#stack] or ''
  local text = before:match('>([^<>]*)$') or ''

  if current == 'pattern' or current == 'Pattern' or current == 'PatternLayout' then
    local key = text:match('%%[-%.%d]*X{([%w_.%-]*)$') or text:match('%%[-%.%d]*mdc{([%w_.%-]*)$')

    if key then
      return { kind = 'mdc', prefix = key }
    end

    local word = text:match('%%[-%.%d]*([%w]*)$')

    if word then
      return { kind = 'conversion', prefix = word, element = current }
    end

    return { kind = 'none', prefix = '' }
  end

  if current == 'level' then
    return { kind = 'level', prefix = text:match('(%w*)$') or '' }
  end

  if current == 'onMatch' or current == 'onMismatch' then
    return { kind = 'match', prefix = text:match('(%w*)$') or '' }
  end

  return { kind = 'text', parent = current, prefix = text:match('(%S*)$') or '' }
end

---Java packages of a project, kept until its files could have changed.
---@param root string
---@return string[]
function M.packages(root)
  return require('java-tools.core.watch').memo(root, 'logging.packages', function()
    local seen, list = {}, {}

    for _, dir in ipairs(require('java-tools.core.project').source_dirs(root, 'main')) do
      for name, kind in vim.fs.dir(dir, { depth = 12 }) do
        if kind == 'file' and name:match('%.java$') then
          local pkg = vim.fs.dirname(name)

          if pkg ~= '.' then
            -- Every parent package is a logger name too.
            local parts = vim.split(pkg:gsub('/', '.'), '.', { plain = true })

            for i = 1, #parts do
              local p = table.concat(parts, '.', 1, i)

              if not seen[p] then
                seen[p] = true
                table.insert(list, p)
              end
            end
          end
        end
      end
    end

    table.sort(list)

    return list, {}
  end)
end

---The MDC keys of a project, and of the text being edited, as completion items.
---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]
function M.mdc_items(ctx)
  local mdc = require('java-tools.tools.logging.mdc')
  local keys = vim.list_extend({}, mdc.keys(ctx.root))

  for _, key in ipairs(mdc.in_text(ctx.text)) do
    if not vim.list_contains(keys, key) then
      keys[#keys + 1] = key
    end
  end

  table.sort(keys)

  if require('java-tools.tools.logging.facts').of(ctx.root).tracing then
    vim.list_extend(keys, { 'traceId', 'spanId' })
  end

  return vim.tbl_map(function(key)
    return { label = key, kind = KIND.Variable, detail = 'MDC key', sortText = key }
  end, keys)
end

---Keys inside `MDC.get("` and the like in Java.
---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.java_completion(ctx)
  if ctx.before:match('MDC%.%a+%(%s*"[%w_.%-]*$') then
    return M.mdc_items(ctx)
  end
end

---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.completion(ctx)
  if not M.kind(ctx.path) then
    return nil
  end

  local before = table.concat(vim.list_slice(ctx.lines, 1, ctx.row), '\n') .. (ctx.row > 0 and '\n' or '') .. ctx.before
  local c = M.context(before)
  local items = {}

  local function add(label, kind, doc, insert, snippet)
    table.insert(items, {
      label = label,
      kind = kind,
      documentation = doc and { kind = 'markdown', value = doc } or nil,
      insertText = insert,
      insertTextFormat = snippet and 2 or 1,
      sortText = ('%04d'):format(#items),
    })
  end

  if c.kind == 'mdc' then
    return M.mdc_items(ctx)
  elseif c.kind == 'element' then
    for _, name in ipairs(M.LOGBACK_CHILDREN[c.parent] or M.LOGBACK_CHILDREN.configuration) do
      local snip = M.SNIPPETS[name]
      -- The `<` is already typed, so the snippet starts after it.
      add(name, KIND.Property, nil, snip and snip:sub(2) or nil, snip ~= nil)
    end
  elseif c.kind == 'attr' and c.attr == 'class' then
    for _, cls in ipairs(M.CLASSES[c.element] or {}) do
      add(cls[1], KIND.Class, cls[2])
    end
  elseif c.kind == 'attr' and c.attr == 'level' or c.kind == 'level' then
    for _, l in ipairs(M.LEVELS) do
      add(l, KIND.EnumMember)
    end
  elseif c.kind == 'match' then
    for _, l in ipairs(M.ON_MATCH) do
      add(l, KIND.EnumMember)
    end
  elseif c.kind == 'attr' and c.attr == 'name' and c.element == 'logger' then
    for _, p in ipairs(M.packages(ctx.root)) do
      add(p, KIND.Module)
    end

    for _, p in ipairs {
      'org.springframework',
      'org.springframework.web',
      'org.springframework.security',
      'org.hibernate.SQL',
      'org.hibernate.orm.jdbc.bind',
      'com.zaxxer.hikari',
      'org.flywaydb',
    } do
      add(p, KIND.Module)
    end
  elseif c.kind == 'attr' and c.attr == 'ref' then
    for name in ctx.text:gmatch('<appender%s+name="([^"]+)"') do
      add(name, KIND.Reference)
    end
  elseif c.kind == 'attr' and c.attr == 'resource' and c.element == 'include' then
    for _, r in ipairs {
      'org/springframework/boot/logging/logback/defaults.xml',
      'org/springframework/boot/logging/logback/console-appender.xml',
      'org/springframework/boot/logging/logback/file-appender.xml',
      'org/springframework/boot/logging/logback/base.xml',
      'org/springframework/boot/logging/logback/structured-console-appender.xml',
    } do
      add(r, KIND.File)
    end
  elseif c.kind == 'conversion' then
    for _, conv in ipairs(M.CONVERSIONS) do
      -- The `%` and any width are already typed; insert the rest.
      local body = conv[3]:gsub('^%%%-?%d*', '')
      add(conv[1], KIND.Function, conv[2], body, body:find('%$') ~= nil)
    end
  end

  return items
end

---@param ctx java-tools.server.Ctx
---@return string|nil
function M.hover(ctx)
  if not M.kind(ctx.path) then
    return nil
  end

  local line, col = ctx.line, ctx.col + 1

  -- A dotted class name under the cursor.
  for s, word, e in line:gmatch('()([%w_.$]+)()') do
    if s <= col and col < e and CLASS_DOC[word] then
      return ('`%s`\n\n%s'):format(word, CLASS_DOC[word])
    end
  end

  -- A conversion word: %word or %-5word.
  for s, word, e in line:gmatch('()%%[-%.%d]*([%a]+)()') do
    if s <= col and col < e and CONVERSION_DOC[word] then
      return ('`%%%s`\n\n%s'):format(word, CONVERSION_DOC[word])
    end
  end
end

return M
