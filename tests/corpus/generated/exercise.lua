-- Compare only the trusted programs produced by cases.ts and assignments.ts.
-- Each run gets a fresh environment, its own inputs and its own callbacks.
local original, recovered = ...

-- Number objects in encounter order so aliases survive across calls. Visit
-- table contents in key order, independently of the VM's hash iteration order.
local function trace()
  local events, objects, ids = {}, {}, {}
  local function value(x)
    local kind = type(x)
    if kind == "table" or kind == "function" then
      if not ids[x] then
        objects[#objects + 1] = x
        ids[x] = #objects
      end
      return kind .. ids[x]
    end
    if kind == "number" then
      if math.type and math.type(x) == "integer" then return "i" .. tostring(x) end
      return string.format("%.17g", x)
    end
    if kind == "string" then return string.format("%q", x) end
    return tostring(x)
  end
  local function record(name, ...)
    local fields = {name}
    for i = 1, select("#", ...) do fields[i + 1] = value(select(i, ...)) end
    events[#events + 1] = table.concat(fields, ",")
  end
  local function finish()
    local i = 1
    while i <= #objects do
      local t = objects[i]
      if type(t) == "table" then
        local keys = {}
        for key in pairs(t) do keys[#keys + 1] = key end
        table.sort(keys, function(a, b) return value(a) < value(b) end)
        for _, key in ipairs(keys) do record("field", t, key, t[key]) end
      end
      i = i + 1
    end
    return table.concat(events, "\n")
  end
  return record, finish
end

local function exercise(path, family, name, scenario)
  local record, finish = trace()
  -- Cross both flags and both truth values of v. In particular, a false
  -- argument must still be able to reach an elseif testing row.ready.
  local ready = scenario % 2 == 0
  local v = ({[2] = false, [3] = 0, [4] = 7})[scenario]
  local function callback(label, result)
    return function(...) record(label, ...) return result, nil, 17 end
  end
  local emit = callback("emit", v)
  local function measure(...) record("measure", ...) return 2 end
  local function update(...) record("update", ...) return 9 end
  local function observe(...) record("observe", ...) return 11 end
  local function iterate(rows) record("iterate", rows) return ipairs(rows) end
  local row = {
    [2] = 6, key = 2, name = "sample", ready = scenario == 2 or scenario == 3, stop = true,
    initial = v, value = 3, base = 5, delta = 4, left = 4, right = 3,
    items = {7, 9}, values = {6, 2}, count = 3, limit = 5, default = 12,
    first = 8, last = 23, seed = 15, preferred = v, replacement = 13, fallback = 19,
    emit = callback("row.emit", v), observe = observe, consume = callback("row.consume", v),
    owner = {emit = callback("owner.emit", v)},
  }
  -- The open-result family also uses a call, varargs or select as
  -- the entire iterator expression. All forms must get a finite iterator.
  local iterator = family == "open-results" and name:match("%-iterator%.luac$")
  local step = 0
  local function nextValue(...)
    record("next", ...)
    step = step + 1
    if step <= 2 then return step, step * 10 end
  end
  local function read(...)
    record("read", ...)
    if iterator then return nextValue end
    if family == "scopes" then return v, nil, 10 end
    return 10, nil, v
  end
  row.read = read
  -- Exponentiation binds more tightly than the length operator.
  setmetatable(row.items, {
    __pow = function(items, n) record("power", items, n) return {1, 2, 3} end,
  })
  local env = {
    ipairs = ipairs, pairs = pairs, select = select, measure = measure, update = update,
    Notify = callback("Notify", v), Finish = callback("Finish", v), Reset = observe, Limit = 4,
    Emit = callback("Emit", v), observe = observe, read = read, consume = callback("consume", v),
    first = callback("first", 1), pair = callback("pair", 2), produce = callback("produce", 3),
    lookup = callback("lookup", 4), change = callback("change", v),
    choose = function(t) record("choose", t) return "emit" end,
    build = function(t) record("build", t) return emit end,
    resolve = function(t) record("resolve", t) return read end,
  }
  local chunk
  if _VERSION == "Lua 5.1" then
    chunk = setfenv(assert(loadfile(path)), env)
  else
    chunk = assert(loadfile(path, "b", env))
  end
  local seeded = chunk(20)
  local run = env.Run
  local function returned(...)
    record("return", ...)
    local first, second = ...
    if type(first) == "function" then
      local function inspect(...)
        record("invoke", ...)
        local nested = ...
        if type(nested) == "function" then record("nested", nested()) end
      end
      inspect(first())
      if type(second) == "function" then
        record("update", second(-7))
        inspect(first())
      end
    elseif type(second) == "function" then
      record("invoke", second())
    end
  end
  if family == "readable" then
    setmetatable(row, {__index = function(_, key) record("index", key) end})
    returned(run(row, ready, callback("probe", v), emit))
  elseif family == "guards" then
    if env.Audit then
      returned(env.Audit({mode = 1, weight = 7, priority = 8}, ready))
    else
      if name:match("^ordered%-") then row.initial = scenario * 2 end
      if name:match("^equal%-") and scenario == 4 then row.initial = row.key end
      returned(run(row, ready, callback("probe", row.ready), emit))
      if row.read ~= read then record("capture", row.read()) end
    end
  elseif family == "assignments" then
    local function destination()
      return setmetatable({}, {
        __newindex = function(t, key, x) record("store", t, key, x) end,
      })
    end
    local out = destination()
    rawset(out, "inner", destination())
    if seeded then
      local box = setmetatable({out = out, slot = 2, resolve = emit}, {
        __index = function(_, key) record("lookup", key) return v end,
      })
      returned(seeded(box, destination(), 3, v, read, 7, 12, nil, 8))
    else
      local function make(t) record("make", t) return out end
      returned(run(make, row, read, emit, v, nil, 14))
    end
  elseif family == "calls" then
    returned(run(row, emit, v, 1, nil, 3))
  elseif family == "captures" then
    local function register(fn) record("register", fn()) end
    returned(run(row, register, emit))
  elseif family == "loops" then
    local rows = {{ready = ready, parts = {{}, {stop = true}}}, {stop = ready, parts = {{}}}}
    returned(run(rows, ready and 1 or 2, iterate, emit))
    record("rows", rows)
  elseif family == "constructors" then
    returned(run(row, read))
  elseif family == "expressions" then
    setmetatable(row, {__index = function(_, key) record("index", key) end})
    returned(run(row, 3, 4, read, emit))
  elseif family == "scopes" then
    returned(run(row, ready, read, emit))
    if type(row.result) == "function" then record("capture", row.result()) end
  elseif family == "open-results" then
    if iterator then
      row.left = nextValue
      returned(run(row, read, emit, nextValue, nextValue))
    else
      returned(run(row, read, emit, 5, nil, v))
    end
  else
    error("Missing exercise for " .. family)
  end
  record("row", row)
  return finish()
end

local checked = 0
for path in io.lines() do
  local family, name = path:match("^%a+/generated/([^/]+)/(.+)$")
  assert(family, path)
  -- Lua 5.2/5.3 can clear the cache of nested closures during collection,
  -- even between two calls in the same function. Compare their identity
  -- under the same conditions and collect only between batches.
  if checked % 32 == 0 then
    collectgarbage("collect")
    collectgarbage("stop")
  end
  for scenario = 1, 4 do
    debug.sethook(function() error("Instruction limit for " .. path) end, "", 1000000)
    local function run(root)
      local ok, result = pcall(exercise, root .. "/" .. path, family, name, scenario)
      if not ok then error(path .. " scenario " .. scenario .. ": " .. tostring(result)) end
      return result
    end
    local before, after = run(original), run(recovered)
    debug.sethook()
    if before ~= after then
      error(path .. " scenario " .. scenario .. "\noriginal\n" .. before .. "\nrecovered\n" .. after)
    end
  end
  checked = checked + 1
end
print(checked)
