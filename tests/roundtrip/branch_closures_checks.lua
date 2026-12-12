local kind, text, entry = make_key({}, true, "x")
assert(kind == "key" and text == "x" and entry.empty and entry.id == 0)
local tag = {}
local rows = {{tag = {}}, {tag = tag, value = "b"}}
kind, text, entry = make_key(rows, false, "y")
assert(kind == "key" and text == "y" and entry["2"] and entry.id == 2)
kind, text, entry = make_key(rows, true, "z")
assert(kind == "found" and text == "#bz" and entry == tag)
tag.mark = "*"
assert(select(2, make_key(rows, true, "z")) == "*z")

local items = {
  {id = 1, kind = "short", hidden = true},
  {id = 2, kind = "full", meta = {skip = true}},
  {id = 3, kind = "full", meta = {}},
  {id = 4, kind = "short"},
  {id = 5},
}
local visits = {}
local function visit(id, meta)
  visits[#visits + 1] = id
  assert(meta == (id == 2 and items[2].meta or id == 3 and items[3].meta or nil))
end
dispatch(items, false, visit)
assert(table.concat(visits, ",") == "3,4,-1")
for _, item in ipairs(items) do assert(item.seen) end
visits = {}
dispatch(items, true, visit)
assert(table.concat(visits, ",") == "1,2,3,4,-1")

local fields = {left = {}, right = {}, other = {}}
local api = {
  fields = fields,
  other = {},
  source = {a = 8, b = 13, get = function(t, k) return t[k] end},
}
local trace = ""
install(api, function(v) trace = trace .. v return v end)
assert(trace == "ydone" and fields.left.get("b") == 13 and fields.right.get("a") == 8)
local value, active = api.other.get()
assert(value == "y" and active)
bind(fields, "@")
assert(fields.done and fields.left.get("a") == "@a")
assert(fields.right.get("b") == "@b" and fields.other.get("c") == "@c")
