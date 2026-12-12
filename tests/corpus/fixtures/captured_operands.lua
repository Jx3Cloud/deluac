local pending = {}
local function consume(row) row.seen = true end
function forget(row)
  local key = row.meta.key
  pending[key] = nil
  consume(row)
end

local counts = { total = 0 }
function clear(row)
  row.left, row.right = {}, {}
  counts.total = counts.total + 1
  return counts.total
end

local values = { "a", "b" }
function exchange(i, j)
  values[i], values[j] = values[j], values[i]
  counts.total = counts.total + 1
  return values, counts.total
end

local builder = {}
function builder:make(opts) return opts end
local fallback = "cold"
local records = {}
function register(row)
  local config = builder:make({ name = row.name or fallback })
  records.last = config
end

function latest() return records.last end

local source = {}
function source.next(t, i) return t[i] end
function source.set(t, i, v) t[i] = v end
function mirror(t)
  local out = {}
  local i = 1
  while true do
    local ready = source.next(t, i)
    if not ready then break end
    source.set(out, i, t[i])
    i = i + 1
  end
  return out
end

function make_reader(row, publish)
  local read
  if row.from then
    read = function() return row.from end
  else
    read = function() return row.to end
  end
  local backup = row.backup
  publish(function() return read() or backup end)
end

function append_available(more, get)
  local out = {}
  while more() do
    out[#out + 1] = get()
  end
  return out
end
