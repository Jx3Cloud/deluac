assert(out.result == 19)
local row = { source = { tag = "x" }, state = { current = {} } }
inspect(row)
assert(row.mark == "test" and row.state.current.kind == "empty")
row.source = { kind = "active", mark = "ok" }
inspect(row)
assert(row.mark == "ok" and row.state.current.kind == "active")
assert(score(4) == 19 and score(5) == 5 and out.sum == 23)
row.left, row.right = true, 11
local first, second = copy_pair(row)
assert(first and second == 11 and row.saved == 11 and row.label == nil)
row.options = { label = "tag" }
copy_pair(row)
assert(row.label == "tag")
assert(describe({ values = { 7 } }) == "[7]")
assert(describe({ values = { "a", "b" } }) == "{a,b}")
