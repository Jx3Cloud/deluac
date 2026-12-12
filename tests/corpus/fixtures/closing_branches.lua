function Resolve(row)
  local result = {}
  local first, second
  do
    local pick
    if row.active then
      pick = row.get
    else
      pick = function() return row.value end
    end
    first = function() return pick() end
    second = function() return pick end
  end
  result.read = first
  result.method = second
  return result
end

function Nest(seed)
  local n = seed + 1
  local read
  do
    local get
    do
      local key = n + 2
      get = function() return key end
    end
    read = function() return get() end
  end
  local other = 7
  return read, other
end

function Recurse(seed)
  local step = seed + 1
  local call
  do
    local value
    call = function() return value or step end
  end
  local function rec(n)
    if n == 0 then return call() end
    return rec(n-1) + 1
  end
  return rec
end

function Switch(seed)
  local out = {}
  do
    local opt = seed.value
    if opt then
      local inc = math.abs(seed.offset)
      out.read = function() return opt + inc end
    end
  end
  return out
end

function Build(seed)
  local n = seed + 2
  local copy
  do
    local obj
    local state = {count = n}
    obj = setmetatable({read = function() return obj end}, {
      __call = function() return state.count end
    })
    state.obj = obj
    copy = obj
    return obj
  end
end

function Alias(seed)
  local out = {}
  local alias = out
  alias.get = function() return seed end
  return out
end

function Labels(list)
  local out = {}
  for i, row in ipairs(list) do
    local name = row.name
    local n = row.value
    out[i] = { name, function() return i, n end }
    if row.last then table.insert(out[i], true) end
  end
  return out
end

function Routes(list)
  local result = {}
  for i, row in ipairs(list) do
    local tag = row.name
    local n = row.value
    if row.active then
      local inc = row.extra
      result[i] = function() return row, n, inc end
      if inc then result[tag] = inc end
    end
  end
  return result
end

function Select(rows)
  local result = {}
  for i, row in ipairs(rows) do
    local name = row.name
    if row.ready then
      local key = row.key
      local choice = row.choice
      if choice then
        result[i] = function() return i, key, choice end
      end
    else
      result[i] = name
    end
  end
  return result
end
