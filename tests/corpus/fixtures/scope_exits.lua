function Scan(cursor, take)
  if cursor then
    do
      local saved = cursor.live and take(cursor)
    end
    if ready() and take(cursor) then return true end
  end
  return false
end

function Collect(factory)
  local watch = function() return factory end
  do
    local keys = factory()
    for _, k in ipairs(keys) do observe(k) end
  end
  local seen = {}
  local ordered = {}
  return function() return seen, ordered, watch end
end

function MapValues(draw, mode)
  do
    local x = 1
    local y = 2
    if mode then x, y = 3, 4 end
    draw(x, y)
  end
  draw("end")
  local x = 9
  return function() return x end
end

function Reset(active)
  do
    local old
    value = old
  end
  clear()
  local old = source
  source = nil
  if active then publish(old) end
  return old
end

local cached
function Exchange(use)
  if use then
    do
      local saved = cached or current
      current = cached or other
      other = saved
    end
    do
      local saved = cached or current
      current = cached or other
      other = saved
    end
  end
  cached = use
end

function Make(read)
  local output
  do
    local alias = read()
    if alias and valid(alias) then
      output = read(alias)
    else
      output = read(false)
    end
  end
  hooks.read = function() return output end
  local id = 2
  hooks.id = function() return id end
end

function Rebind(make, use)
  local context = {}
  do
    local value = make(context)
    local combine = function(s) return s + 1 end
    local step = function(v) return combine(v) end
    use(value, step)
  end
  local x, y
  local more = 1
  local function call() return x, y, more end
  return call
end
