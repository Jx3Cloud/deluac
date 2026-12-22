-- The caller can observe a callee's last result through its stack.
collectgarbage("stop")
local held = setmetatable({}, { __mode = "v" })
local function hold()
  local item = {}
  held[1] = item
  return item
end
local function save(make)
  local unused = make()
end
function Save(make)
  local unused = make()
end
local row = setmetatable({}, {
  __index = function()
    collectgarbage()
    print(held[1] ~= nil)
  end
})
local function observe(spill, make, obj)
  spill(make)
  return obj.x, 1, 2
end
observe(save, hold, row)
observe(Save, hold, row)

-- The key is never read explicitly, yet its function is called.
local callbacks = {}
function callbacks.run(make)
  local unused = make()
end
local _, callback = next(callbacks)
observe(callback, hold, row)
