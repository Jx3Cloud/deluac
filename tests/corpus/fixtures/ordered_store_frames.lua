local function wrap(opts, run)
  return function() return run(opts) end
end

local data = {}
local number = 7
data.read = wrap({ value = 3 }, function(opts)
  return opts.value + number
end)
local function get()
  return number
end
function Read()
  return data.read(), get()
end

function Describe(out, list)
  for i, item in ipairs(list) do
    out.index, out.size = i, #list
    out.last = item
    out.half = math.floor(0.5 * i)
  end
end

function Reset(out)
  if out == nil then return end
  out.live = nil
  out.x, out.y, out.z = nil, nil, nil
  out.done = nil
  out = nil
  string.gsub("a", ".", function() return "" end)
end

local records = {}
function Init(list)
  records.a, records.b, records.c = { count = {} }, {}, {}
  for i, name in ipairs(list) do
    records.a.count[name] = i
  end
  return records
end

local left, right
function ResetPair(check)
  if check then
    left, right = {}, {}
    check(left, right, function() end)
  end
  return left, right
end
