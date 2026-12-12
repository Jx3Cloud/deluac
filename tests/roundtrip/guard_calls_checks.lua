local calls = 0
local function fetch()
  calls = calls + 1
  return "b"
end
assert(lookup(fetch, true) == "skip" and calls == 0)
assert(lookup(fetch, false) == "second" and calls == 1)
local output = {}
local function show(value)
  output[#output + 1] = value
end
announce(show, "ok")
assert(output[1] == "[]ok")

local function count(rows)
  calls = calls + 1
  return #rows
end
local function empty(rows) return count(rows) == 0 end
local result = {rows = {"data"}}
reader("all", empty, show)(result)
reader("off", empty, show)({})
assert(calls == 1 and output[2] == result)
local inspect = reader("some", empty, show)
inspect({})
inspect(result)
assert(calls == 3 and output[3] == result)
assert(check_rows(nil, result, count) == nil)
assert(check_rows(false, {}, count) and not check_rows(true, nil, count))
assert(calls == 3)
assert(not check_rows(true, {}, count) and check_rows(true, result, count))
assert(calls == 5)

assert(visit_rows(nil, show) == false)
visit_rows({"a", false, true, 0, "unused"}, show)
visit_rows("done", show)
assert(#output == 6 and output[4] == "a" and output[5] == 3 and output[6] == "done")
