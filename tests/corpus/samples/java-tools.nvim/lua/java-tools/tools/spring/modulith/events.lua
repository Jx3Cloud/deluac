---@mod java-tools.tools.spring.modulith.events application events
---
---@brief [[
---Who publishes each event and who listens to it: `publishEvent(...)` and
---`registerEvent(...)` calls on one side, methods annotated
---@ApplicationModuleListener, @EventListener or @TransactionalEventListener on the other.
---@brief ]]

local scanner = require('java-tools.java.scanner')
local util = require('java-tools.core.util')

local M = {}

local LISTENERS = { 'ApplicationModuleListener', 'EventListener', 'TransactionalEventListener' }

---@class java-tools.modulith.EventSite
---@field event string Simple name of the event type.
---@field kind 'publish'|'listen'
---@field path string
---@field row integer
---@field col integer
---@field where string `Type#method` for listeners, the file name for publishers.

local cache = setmetatable({}, { __mode = 'k' })

---The type of a variable passed to publishEvent, from its declaration above.
---@param text string
---@param upto integer
---@param name string
---@return string|nil
local function variable_type(text, upto, name)
  local before = text:sub(1, upto)
  local ty, init
  local pesc = util.pesc(name)

  for t, i in before:gmatch('([%w_.<>]+)%s+' .. pesc .. '%s*=%s*([^;]+);') do
    ty, init = t, i
  end

  if ty == 'var' then
    return init and init:match('^%s*new%s+([%w_.]+)')
  end

  if not ty then
    for t in before:gmatch('([%w_.<>]+)%s+' .. pesc .. '%s*[,)]') do
      ty = t
    end
  end

  return ty and scanner.simple(ty)
end

---Event types published in a piece of source text, with their offsets.
---@param text string
---@return { event: string, offset: integer }[]
function M.published(text)
  local out = {}

  for _, call in ipairs { 'publishEvent', 'registerEvent' } do
    for s, arg in text:gmatch('()' .. call .. '%s*(%b())') do
      local inner = vim.trim(arg:sub(2, -2))
      local event = inner:match('^new%s+([%w_.]+)')

      if not event and inner:match('^[%w_]+$') then
        event = variable_type(text, s, inner)
      end

      if event then
        table.insert(out, { event = scanner.simple(event), offset = s })
      end
    end
  end

  return out
end

---Event type a listener method takes: its annotation's `classes`, else its parameter.
---@param meth java-tools.java.Method
---@return string|nil
function M.listened(meth)
  local ann = scanner.find_any(meth.annotations, LISTENERS)

  if not ann then
    return nil
  end

  local classes = scanner.arg_text(ann, 'classes') or scanner.arg_text(ann, 'value')
  local first = classes and classes:match('([%w_.]+)%.class')

  if first then
    return scanner.simple(first)
  end

  return meth.params[1] and scanner.simple(meth.params[1].type)
end

---Every publisher and listener in the project's main sources.
---@param root string
---@param model java-tools.index.Model
---@return java-tools.modulith.EventSite[]
function M.sites(root, model)
  if cache[model] then
    return cache[model]
  end

  local out = {}

  for name, list in pairs(model.types) do
    for _, entry in ipairs(list) do
      if entry.path:find('/src/main/', 1, true) then
        for _, meth in ipairs(entry.type.methods) do
          local event = M.listened(meth)

          if event then
            table.insert(out, {
              event = event,
              kind = 'listen',
              path = entry.path,
              row = meth.row,
              col = meth.col,
              where = name .. '#' .. meth.name,
            })
          end
        end
      end
    end
  end

  for path in pairs(require('java-tools.java.index').get(root).files) do
    if path:find('/src/main/', 1, true) then
      local text = util.file_text(path) or ''

      if text:find('publishEvent', 1, true) or text:find('registerEvent', 1, true) then
        local starts = scanner.line_starts(text)

        for _, p in ipairs(M.published(text)) do
          local row, col = scanner.rc(starts, p.offset)
          table.insert(
            out,
            { event = p.event, kind = 'publish', path = path, row = row, col = col, where = vim.fs.basename(path) }
          )
        end
      end
    end
  end

  table.sort(out, function(a, b)
    return a.event .. a.kind .. a.path .. a.row < b.event .. b.kind .. b.path .. b.row
  end)

  cache[model] = out

  return out
end

---Sites of one event of one kind.
---@param sites java-tools.modulith.EventSite[]
---@param event string
---@param kind 'publish'|'listen'
---@return java-tools.modulith.EventSite[]
function M.of(sites, event, kind)
  return vim.tbl_filter(function(s)
    return s.event == event and s.kind == kind
  end, sites)
end

---The event at the cursor and the other side to show: listeners of a publishEvent
---call, publishers for a listener method.
---@param sites java-tools.modulith.EventSite[]
---@param path string
---@param row integer
---@param line string
---@return string|nil event, 'publish'|'listen'|nil other_side
function M.at(sites, path, row, line)
  for _, s in ipairs(sites) do
    if s.path == path and s.row == row then
      return s.event, s.kind == 'publish' and 'listen' or 'publish'
    end
  end

  -- A listener's annotation or signature may span lines above or below its name.
  local nearest

  for _, s in ipairs(sites) do
    if s.kind == 'listen' and s.path == path and math.abs(s.row - row) <= 3 then
      nearest = s
    end
  end

  if nearest then
    return nearest.event, 'publish'
  end

  -- The name of an event type.
  for word in line:gmatch('[%w_]+') do
    for _, s in ipairs(sites) do
      if s.event == word then
        return word, nil
      end
    end
  end
end

return M
