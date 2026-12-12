assert(count_scores({ 2, -1, 5, 0, 9 }) == 7)
assert(count_scores({ 0 }) == 0)
assert(count_scores({}) == 0)

local rows = capture_rows({ "first", false, "third" })
assert(rows[1]() == "first" and rows[2] == nil)
assert(rows[3]() == "third" and rows[1]() == "first")

local seen = {}
collect_ready({ 1, 2, 3 }, function(item)
  seen[item] = (seen[item] or 0) + 1
  assert(seen[item] <= item)
  return seen[item] == item
end)
assert(seen[1] == 1 and seen[2] == 2 and seen[3] == 3)

local n = 4
local queue = {
  pop = function()
    n = n - 1
    assert(n >= 0)
    return n
  end,
  reset = function() n = 4 end,
  count = function() return n end
}
assert(wait_or_reset(queue, true) == 0)
assert(wait_or_reset(queue, false) == 4)

local labels = make_labels({ { enabled = true }, false, { key = "custom", suffix = "!" } })
assert(labels[1]() == "ACTIVE" and labels[2] == nil)
local text, suffix = labels[3]()
assert(text == "CUSTOM" and suffix == "!")

local data = {
  a = { title = "sun", suffix = ".", kind = 3 },
  b = { ignore = true },
  c = { kind = 4 },
  d = false,
}
local by_key = make_labels_by_key(data)
local name, ending, tag, context, record = by_key.a()
assert(name == "SUN" and ending == "." and tag == 3 and record == data.a)
assert(not by_key.b and not by_key.d)
local other, _, other_tag, other_context, other_record = by_key.c()
assert(other == "INACTIVE" and other_tag == 4 and other_record == data.c)
assert(context ~= other_context)
