---@mod java-tools.tools.spring.openapi.yaml ordered YAML and JSON
---
---@brief [[
---OpenAPI documents read best with keys in a fixed order, so specs diff cleanly.
---`map()` makes a table that remembers the order keys were set in, and `list()` an
---array that stays an array when empty. Plain tables fall back to a known key order
---and then alphabetical.
---
---`decode` reads the YAML OpenAPI files people write: block maps and lists, plain and
---quoted scalars, `|` and `>` blocks, flow `[a, b]` and `{a: b}`, comments. Anchors
---and tags are not supported.
---@brief ]]

local decode = require('java-tools.tools.spring.openapi.yaml.decode')
local encode = require('java-tools.tools.spring.openapi.yaml.encode')
local order = require('java-tools.tools.spring.openapi.yaml.order')

return {
  map = order.map,
  list = order.list,
  keys = order.keys,
  encode = encode.encode,
  encode_json = encode.encode_json,
  decode = decode.decode,
}
