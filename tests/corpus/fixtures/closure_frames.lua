function Snapshot(seed)
  local result
  do
    local read
    local state = { count = seed }
    read = function() return state.count end
    state.read = read
    result = read
  end
  return { value = result }
end

function Export(parent)
  local box
  do
    local object
    local base = parent
    local methods = {}
    methods.__index = methods
    setmetatable(methods, base)
    object = setmetatable({ load = function() return object end }, {
      __call = function() return methods end,
      __index = function() return base end
    })
    methods.box = object
    box = object
  end
  return { value = box }
end

function Capture(row)
  local box = {}
  do
    local first = row.x
    local state = {}
    local label = tostring(row.y)
    state.x = first
    box.read = function() return first, state.x end
    box.more = function() return label end
  end
  return box
end

function Numbers(seed)
  local result
  do
    local a = math.abs(seed)
    local b = tostring(a)
    local c = a + seed
    local d = a * 10
    result = {a, b, c, d}
  end
  return { numbers = result }
end
