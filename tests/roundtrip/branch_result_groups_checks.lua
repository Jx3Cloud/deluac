local target = {}
function target:read() return 2, 3 end
function target:valid() return self.ready end
function target:build(x, y) return x + y, x, y end
local root = {}
local result, message = start(root, target)
assert(result == nil and message == "invalid")
target.ready = true
result, message = start(root, target)
assert(root.data == 5 and root.b == 3 and result[1] == 2 and message == nil)
target.ready = false
assert(start(root, target)[1] == 2)

function target:left() return 5 end
function target:right() return 7 end
function target:values() return self.value, 2, 1 end
target.value = 1
assert(adjust(0, true, target) == 5)
target.swap = true
assert(adjust(0, true, target) == 7)
target.value = -4
assert(adjust(0, true, target) == 5)
assert(adjust(9, false, target) == 9)
