---@mod java-tools.tools.maven.pom.parse the pom.xml parser
---
---@brief [[
---Parses XML into nodes with byte positions, and walks them by child name or slash path.
---Comments, CDATA, processing instructions and the doctype are skipped.
---@brief ]]

local M = {}

---@class java-tools.pom.Node
---@field name string
---@field path string Slash-joined element names from the root, like `project/dependencies/dependency`.
---@field open_s integer 1-based byte where `<name` starts.
---@field open_e integer Byte of the `>` that ends the open tag.
---@field close_s integer|nil Byte where `</name>` starts. Nil when self-closing.
---@field close_e integer|nil
---@field text string|nil Trimmed text of a leaf element.
---@field text_s integer|nil Byte where the trimmed text starts.
---@field text_e integer|nil
---@field children java-tools.pom.Node[]
---@field parent java-tools.pom.Node|nil

---Parses XML into nodes with byte positions. Skips comments, CDATA, `<?..?>` and doctype.
---@param text string
---@return java-tools.pom.Node root a virtual node whose children are the top elements
function M.parse(text)
  local root = { name = '', path = '', children = {}, open_s = 0, open_e = 0 }
  local stack = { root }
  local i = 1
  local n = #text

  while i <= n do
    local lt = text:find('<', i, true)

    if not lt then
      break
    end

    if text:sub(lt, lt + 3) == '<!--' then
      local e = text:find('-->', lt + 4, true)
      i = e and e + 3 or n + 1
    elseif text:sub(lt, lt + 8) == '<![CDATA[' then
      local e = text:find(']]>', lt + 9, true)
      i = e and e + 3 or n + 1
    elseif text:sub(lt + 1, lt + 1) == '?' or text:sub(lt + 1, lt + 1) == '!' then
      local e = text:find('>', lt + 1, true)
      i = e and e + 1 or n + 1
    elseif text:sub(lt + 1, lt + 1) == '/' then
      local name, e = text:match('^</%s*([%w_.:-]+)%s*>()', lt)
      local top = stack[#stack]

      if name and top ~= root then
        -- Close up to the matching element so stray tags don't derail the rest.
        while #stack > 1 and stack[#stack].name ~= name do
          table.remove(stack)
        end

        local node = stack[#stack]

        if node ~= root then
          node.close_s = lt
          node.close_e = e - 1

          if #node.children == 0 then
            local inner = text:sub(node.open_e + 1, lt - 1)
            local lead = inner:find('%S')

            if lead then
              local trail = #inner - (inner:reverse():find('%S') or 1) + 1
              node.text = inner:sub(lead, trail)
              node.text_s = node.open_e + lead
              node.text_e = node.open_e + trail
            else
              node.text = ''
            end
          end

          table.remove(stack)
        end
      end

      i = (e or lt + 2)
    else
      local name = text:match('^<([%w_.:-]+)', lt)

      if not name then
        i = lt + 1
      else
        -- Find the end of the tag, skipping quoted attribute values.
        local j = lt + #name + 1
        local quote

        while j <= n do
          local c = text:sub(j, j)

          if quote then
            if c == quote then
              quote = nil
            end
          elseif c == '"' or c == "'" then
            quote = c
          elseif c == '>' then
            break
          end

          j = j + 1
        end

        local parent = stack[#stack]
        local node = {
          name = name,
          path = parent.path == '' and name or (parent.path .. '/' .. name),
          open_s = lt,
          open_e = j,
          children = {},
          parent = parent,
        }

        table.insert(parent.children, node)

        if text:sub(j - 1, j - 1) ~= '/' then
          table.insert(stack, node)
        end

        i = j + 1
      end
    end
  end

  return root
end

---First child named `name`.
---@param node java-tools.pom.Node
---@param name string
---@return java-tools.pom.Node|nil
function M.child(node, name)
  for _, c in ipairs(node.children) do
    if c.name == name then
      return c
    end
  end
end

---Text of child `name`, or nil.
---@param node java-tools.pom.Node
---@param name string
---@return string|nil
function M.child_text(node, name)
  local c = M.child(node, name)
  return c and c.text
end

---Node at a slash path below `node`, like `dependencies/dependency`.
---@param node java-tools.pom.Node
---@param path string
---@return java-tools.pom.Node|nil
function M.find(node, path)
  for name in path:gmatch('[^/]+') do
    node = M.child(node, name)

    if not node then
      return nil
    end
  end

  return node
end

return M
