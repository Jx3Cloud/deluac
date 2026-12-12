local node = Tree(23)
for i = 8, 1, -1 do
  assert(node.level == i and #node.children == 1)
  node = node.children[1]
end
assert(node.name == "leaf" and node.value == 23)
local primary = Pair({ id = 7, primary = true, index = 0, cool = true })
assert(primary[1] == 7 and primary[2] == "blue")
assert(Pair({ primary = true, index = 0 })[2] == "red")
assert(Pair({ index = 1, cool = true })[2] == "silver")
assert(Pair({ primary = true, index = 1 })[2] == "gold")
assert(Pair({ index = 0 })[2] == "sand")
