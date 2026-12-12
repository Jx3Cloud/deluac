function make_key(rows, enabled, text)
  local label = "none"
  local size = #rows
  if size == 0 then
    label = "empty"
  else
    local entry = rows[1]
    if entry then
      local seen = 0
      local last
      for _, row in ipairs(rows) do
        if row.tag then
          last = row
          seen = seen + 1
        end
      end
      if seen > 0 then
        if not enabled then
          label = tostring(seen)
        else
          local tag = last.tag
          local suffix, prefix
          local function format(value)
            return prefix .. value, tag
          end
          if tag.mark then
            prefix = tag.mark
          else
            suffix = last.value
            prefix = "#" .. suffix
          end
          return "found", format(text)
        end
      end
    end
  end
  return "key", text, {[label] = true, id = size}
end

function dispatch(rows, force, visit)
  for _, row in ipairs(rows) do
    if not force and (row.hidden or row.meta and row.meta.skip) then
    elseif row.kind == "short" then
      visit(row.id)
    elseif row.kind == "full" then
      visit(row.id, row.meta)
    else
      visit(-1)
    end
    row.seen = true
  end
end

function install(api, build)
  do
    local source = api.source
    local get = source.get
    local f, g
    local function read(k) return get(source, k) end
    local function left() return read(f) end
    local function right() return read(g) end
    api.fields.left.get = function(v) f = v return left() end
    api.fields.right.get = function(v) g = v return right() end
    local other = build("y")
    local active = true
    api.other.get = function() return other, active end
  end
  build("done")
end

function bind(fields, prefix)
  do
    local a, b, c
    local function one() return prefix .. a end
    fields.left.get = function(value) a = value return one() end
    local function two() return prefix .. b end
    fields.right.get = function(value) b = value return two() end
    local function three() return prefix .. c end
    fields.other.get = function(value) c = value return three() end
  end
  fields.done = true
end
