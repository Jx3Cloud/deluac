---@mod java-tools.tools.analysis.xml reading analysis reports
---
---@brief [[
---Reports are XML where the facts sit in attributes. This adds the attributes and the
---unescaped text to the nodes of the pom parser, which already knows where every
---element starts and ends and copes with large files.
---@brief ]]

local parse = require('java-tools.tools.maven.pom.parse')

local M = {}

---@class java-tools.analysis.Node : java-tools.pom.Node
---@field attrs table<string, string> Attribute values, unescaped.
---@field children java-tools.analysis.Node[]
---@field text string|nil Unescaped text of a leaf element.

local ENTITIES = { lt = '<', gt = '>', amp = '&', quot = '"', apos = "'" }

---@param s string
---@return string
function M.unescape(s)
  return (
    s:gsub('&(#?%w+);', function(name)
      local code = name:match('^#x(%x+)$')

      if code then
        return utf8.char(tonumber(code, 16))
      end

      code = name:match('^#(%d+)$')

      return code and utf8.char(tonumber(code)) or ENTITIES[name]
    end)
  )
end

---@param node java-tools.analysis.Node
---@param source string
local function decorate(node, source)
  local tag = source:sub(node.open_s, node.open_e)
  node.attrs = {}

  for name, _, value in tag:gmatch('([%w_:.-]+)%s*=%s*(["\'])(.-)%2') do
    node.attrs[name] = M.unescape(value)
  end

  node.text = node.text and M.unescape(node.text)

  for _, child in ipairs(node.children) do
    decorate(child, source)
  end
end

---Parses a report into nodes that have `attrs`.
---@param source string
---@return java-tools.analysis.Node root a virtual node whose children are the top elements
function M.read(source)
  local root = parse.parse(source)

  for _, child in ipairs(root.children) do
    decorate(child, source)
  end

  return root
end

---Children of `node` named `name`.
---@param node java-tools.analysis.Node
---@param name string
---@return java-tools.analysis.Node[]
function M.all(node, name)
  return vim.tbl_filter(function(c)
    return c.name == name
  end, node.children)
end

---First child of `node` named `name`.
---@param node java-tools.analysis.Node
---@param name string
---@return java-tools.analysis.Node|nil
function M.first(node, name)
  return parse.child(node, name)
end

return M
