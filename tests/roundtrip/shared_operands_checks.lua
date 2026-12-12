local calls = 0
local function fetch(opts)
  assert(opts.active)
  calls = calls + 1
  return {id = 3}
end
assert(label("aux", 1, fetch) == "secondary" and calls == 0)
assert(label("other", 1, fetch) == "normal" and calls == 0)
assert(label("main", 3, fetch) == "here")
assert(label("main", 4, fetch) == "away" and calls == 2)

local function empty(t) return next(t) == nil end
local function list(t)
  assert(not empty(t))
  return t[1] ~= nil
end
local data = {5}
local row = {id = 1}
assert(empty(listify(nil, empty, list)))
assert(listify(data, empty, list) == data)
assert(listify(row, empty, list)[1] == row)

local function check(prior)
  calls = calls + 1
  return prior.index
end
assert(include({active = true, index = 1}, {}, nil, check) == true)
row.active, row.index = true, 2
assert(include(row, nil, nil, check) == nil)
assert(include(row, false, nil, check) == false and calls == 2)
assert(include(row, row, {index = 3}, check) == false)
assert(include(row, row, {index = 4}, check) == true and calls == 4)
assert(formatter(true, "id")("[", "]", nil, true) == "[(id)]")
assert(formatter(false, "id")("[", "]", true, nil) == "[id]")

local function fallback()
  calls = calls + 1
  return "new"
end
for _, pick in ipairs({choose, choose_direct}) do
  assert(pick(false, 1, nil, fallback) == "skip")
  assert(pick(true, 0, nil, fallback) == nil)
  assert(pick(true, 1, "old", fallback) == "old")
  assert(pick(true, 1, false, fallback) == "new")
end
assert(calls == 6)
