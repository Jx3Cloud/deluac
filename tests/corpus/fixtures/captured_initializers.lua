function bracket(value)
  local prior = value
  local key = "[" .. tostring((function() return prior end)()) .. "]"
  local function get() return key end
  return get
end

function divide(value, base)
  local step = base
  local n = value / (function() return step end)() * 3
  local function get() return n end
  return get
end

function makeTable(value)
  local prior = value
  local t = {}
  t.read = function() return prior end
  t.write = function(v) prior = v end
  t.get = function() return t end
  return t
end

function process(row, sink, get)
  do
    local a, b = 2, 4
    sink(a, b)
  end
  do
    local a = get(1) + row.a + row.b
    local b = a * 2
    sink(a, b)
  end
  do
    local a = row.left
    local b = get(2) + get(3)
    sink(a, b)
  end
  do
    local a = row.x / math.pi
    local b = a
    sink(a, b)
  end
  do
    local a = row.x + row.y + get(4)
    sink(a)
  end
end
