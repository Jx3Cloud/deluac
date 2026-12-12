local batches = {{3, 4}, {8}}
local index, sum = 0, 0
local function read()
  index = index + 1
  return batches[index]
end
local function add(n) sum = sum + n end
assert(chunks(read, 2, add) == 3 and index == 2 and sum == 15)
assert(chunks(read, 2, add) == 0 and index == 3)

local source = {last = 12, events = {}}
function source:log(event) table.insert(self.events, event) end
function source:wait(step) return step > 1, "waiting" end
function source:get(pos) return pos == 6 end
local value, status = probe(source, 4, 5)
assert(value == nil and status == "done")
assert(source.events[1] == 4 and source.events[2] == "waiting")
assert(source.events[3] == 6)

for _, select_item in ipairs({pick, pick_reusing_local}) do
  local context = {keys = {"blue"}, items = {}}
  assert(select_item(context, "red") == 0)
  assert(select_item(context, "blue") == 1)
  assert(select_item(context, "blue") == 1)
  assert(context.items[1].name == "blue" and context.enabled.blue)
end
