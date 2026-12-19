-- An explicit call keeps the caller's locals below its callee.
-- Collect inside the call to distinguish a local from a reused test slot.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function make()
  local value = {}
  held[1] = value
  return value
end
local function observe()
  collectgarbage()
  print(held[1] ~= nil)
  return 7, 8
end

local function call(make, observe, arg)
  local item = make(arg)
  if not item then return arg end
  observe()
  return 1
end
local function scalar(make, observe, arg)
  local item = make(arg)
  if not item then return arg end
  return (observe())
end
local function loop(make, observe, arg)
  local item = make()
  if item == false then return arg end
  for i = 1, 2 do observe(i) end
end
local function inverted(make, observe, arg)
  local missing = not make()
  if not missing then
    arg = 1
    observe()
  end
  return arg
end
local function temporary(make, observe, arg)
  if not make(arg) then return arg end
  observe()
  return 1
end
local function cleared(make, observe, arg)
  local item = make(arg)
  if not item then return arg end
  item = nil
  observe()
  return item
end

-- A false comparison must release the object before the callback.
local function compared(src, observe, arg)
  local missing = src.value == nil
  if missing then return arg else
    if not arg then observe() end
    observe()
  end
end
local function tail(make, observer, arg)
  local item = make(arg)
  if not item then return arg end
  return observer()
end
local function protected(make, observer, arg, fn)
  local item = make(arg)
  if not item then return arg end
  return fn(observer)
end

print(call(make, observe, true))
print(scalar(make, observe, true))
loop(make, observe, true)
print(inverted(make, observe, true))
print(temporary(make, observe, true))
print(cleared(make, observe, true))
print(compared(setmetatable({}, { __index = make }), observe, true))
-- A native tail call can collect before the caller's frame is gone.
tail(make, collectgarbage, true)
print(held[1] ~= nil)
print(protected(make, observe, true, pcall))
