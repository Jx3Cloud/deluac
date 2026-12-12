local rows = {
  { tag = "first", a = 2, b = 3, c = 5 },
  { tag = "last", a = 7, b = 11, c = 13, done = true },
  { a = 17, b = 19, c = 23 },
}
local callbacks = {}
local function save(f)
  callbacks[#callbacks + 1] = f
end
stop_at(rows, save)
stop_at({}, save)
assert(#callbacks == 1 and callbacks[1]() == "last")
watch_rows(rows, save)
assert(#callbacks == 3 and callbacks[2]() == "first" and callbacks[3]() == "last")
save_total({ limit = 2, lower = 1, upper = 5, step = 10 }, save)
save_total({ limit = 2, lower = 4 }, save)
assert(#callbacks == 4 and callbacks[4]() == 16)
local results = {}
delayed_totals(rows, function(key, value, b, c)
  results[#results + 1] = { key, value, b, c }
end)
for i, row in ipairs(rows) do
  local pair = results[i]
  local item, tag = pair[1]()
  assert(item == row and tag == row.tag)
  assert(pair[2]() == row.a and pair[3] == row.b and pair[4] == row.c)
end
local skipped = {}
visit_pairs(rows, save, function(row) skipped[#skipped + 1] = row end)
assert(#callbacks == 6 and #skipped == 1 and skipped[1] == rows[3])
rows[1].a = 100
local tag, amount = callbacks[5]()
assert(tag == "first" and amount == 2)
tag, amount = callbacks[6]()
assert(tag == "last" and amount == 7)
rows[1].skip = true
visit_pairs(rows, save, function(row) skipped[#skipped + 1] = row end)
assert(#callbacks == 7 and #skipped == 2)
