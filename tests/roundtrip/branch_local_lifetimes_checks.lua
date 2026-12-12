local function query(key)
  if key == "bad" then return nil, "error" end
  if key == "old" then return 1, nil, true, 4 end
  return 2, nil, false, 5
end
local value, reason = choose_result(query, "old", "offline")
assert(value == nil and reason == "no data")
assert(select(2, choose_result(query, "bad")) == "error")
assert(select(2, choose_result(query, "new")) == 5)
assert(select(4, choose_result(query, "old", "online")) == 5)

local reported
local names = collect_names({{ name = "Ada" }, { name = "Lin" }}, function(arg)
  reported = arg
  return true
end)
assert(reported == names and table.concat(names, ",") == "Ada,Lin")
assert(select(3, format_port("test", 443, true)) == "test")
assert(select(3, format_port("test", 8080, false)) == "test:8080")

local reader, writer, mode = find_modules(function(key)
  if key == "reader" then return true, "in" end
  if key == "writer" then return false end
  return "out"
end)
assert(reader == "in" and writer == "out" and mode("ok") == 2)

local function rows()
  local i = 0
  return function()
    i = i + 1
    if i <= 3 then return i end
  end
end
local result = get_duration(function() return 9 end, rows, 4, function(delta)
  reported = delta
end)
assert(result[3] == 3 and reported == 5)
local a, b = handle_task(function() return false end, "absent")
assert(a == "absent" and b == "absent")

local _, warning = checked_label(function() return {} end, {}, function(msg)
  reported = msg
end)
assert(warning == "missing" and reported == warning)
local function exchange(key)
  if key == "task:a" then return true, "confirm" end
  if key == "task:b" then return false, "busy" end
  return true
end
assert(notify_once(exchange, "a", function(key) reported = key end))
assert(reported == "a")
assert(select(2, notify_once(exchange, "b")) == "busy")
