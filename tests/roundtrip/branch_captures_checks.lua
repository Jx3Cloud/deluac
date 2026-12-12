local function echo(value) return value end
local row = {key = "a", text = "answer", name = "Ada"}
assert(make_writer(true, echo)(row).field == "Ada")
row.main = "main"
local record = make_writer(false, echo)(row)
assert(record.field == "main" and record.flag == false)

local function pair(item) return item.key, item.text end
local quick = dispatch(echo, pair, true)(row, 1)
local lazy = dispatch(echo, pair, false)(row, 2)
row.text = "changed"
assert(quick[1] == "a" and quick[2] == "answer" and quick[3] == 1)
assert(lazy[1] == "a" and lazy[2]() == "answer" and lazy[3] == 2)

local api = {source = 14}
function api.refresh() api.status = "ready" end
function api.range(n) return 3, n end
function api.apply(mark) mark() return 7 end
local run = parse(api)
assert(run(true) == 0 and run(true) == 11)
local failed, result = run(false)
assert(failed and result == 7)

local options = {level = 9}
local enabled, copy = configure(options, "active", "default")()
assert(enabled and copy.name == "default" and copy.level == 9)
assert(options.name == nil and copy ~= options)
local _, original = configure(options, false, "unused")()
assert(original == options)
assert(build_reader()() == "A!b")
