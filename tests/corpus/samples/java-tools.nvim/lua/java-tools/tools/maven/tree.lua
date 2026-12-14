---@mod java-tools.tools.maven.tree dependency:tree parsing
---
---@brief [[
---Turns `mvn dependency:tree` output into nodes, one tree per module, and finds
---conflicts in the verbose form (`-Dverbose`).
---@brief ]]

local M = {}

---@class java-tools.DepNode
---@field g string
---@field a string
---@field type string
---@field classifier string|nil
---@field v string
---@field scope string|nil
---@field omitted string|nil Why Maven left it out, in verbose output.
---@field children java-tools.DepNode[]
---@field depth integer

---Parses `g:a:type[:classifier]:v[:scope]`.
---@param s string
---@return java-tools.DepNode|nil
function M.coord(s)
  local p = vim.split(s, ':', { plain = true })

  if #p < 4 then
    return nil
  end

  local node = { g = p[1], a = p[2], type = p[3], children = {}, depth = 0 }

  if #p == 4 then
    node.v = p[4]
  elseif #p == 5 then
    node.v, node.scope = p[4], p[5]
  else
    node.classifier, node.v, node.scope = p[4], p[5], p[6]
  end

  return node
end

---@param lines string[]
---@return java-tools.DepNode[] roots one per module
function M.parse(lines)
  local roots = {}
  local stack = {}

  for _, raw in ipairs(lines) do
    local line = raw:gsub('^%[%a+%]%s?', '')

    if line:match('^%-%-%-') then
      stack = {}
    else
      local prefix, rest = line:match('^([|+\\%- ]*[+\\]%- )(.+)$')

      if prefix then
        local depth = #prefix / 3
        local omitted
        local body = rest:match('^%((.*)%)$')

        local managed_from = rest:match('version managed from ([^;%)]+)')

        if body then
          local coord_part, why = body:match('^(%S+)%s+%-%s+(.+)$')
          omitted = why
          rest = coord_part or body:match('^(%S+)')
        else
          rest = rest:match('^(%S+)')
        end

        local node = M.coord(rest)

        if node and stack[depth] then
          node.depth = depth
          node.omitted = omitted

          if managed_from and managed_from ~= node.v then
            node.managed_from = managed_from
          end
          table.insert(stack[depth].children, node)
          stack[depth + 1] = node

          for d = depth + 2, #stack do
            stack[d] = nil
          end
        end
      elseif not line:find('%s') and line:find(':') then
        local node = M.coord(line)

        if node then
          table.insert(roots, node)
          -- stack[d] is the parent of nodes at depth d, so depth 1 hangs off the root.
          stack = { node }
        end
      end
    end
  end

  return roots
end

---Calls `fn` for every node below the roots.
---@param roots java-tools.DepNode[]
---@param fn fun(node: java-tools.DepNode, parents: java-tools.DepNode[])
function M.walk(roots, fn)
  local function go(node, parents)
    for _, c in ipairs(node.children) do
      fn(c, parents)
      table.insert(parents, c)
      go(c, parents)
      table.remove(parents)
    end
  end

  for _, r in ipairs(roots) do
    go(r, { r })
  end
end

---Artifacts that appear with more than one version, from verbose output.
---@param roots java-tools.DepNode[]
---@return { id: string, versions: string[], winner: string|nil, paths: string[] }[]
function M.conflicts(roots)
  local seen = {} ---@type table<string, { versions: table<string, boolean>, winner: string|nil, paths: string[] }>

  M.walk(roots, function(node, parents)
    local id = node.g .. ':' .. node.a
    local entry = seen[id] or { versions = {}, paths = {} }
    seen[id] = entry
    entry.versions[node.v] = true

    if not node.omitted or not node.omitted:find('conflict') then
      entry.winner = entry.winner or node.v
    end

    local chain = {}

    for _, p in ipairs(parents) do
      table.insert(chain, p.a)
    end

    table.insert(chain, node.a .. ':' .. node.v .. (node.omitted and (' (' .. node.omitted .. ')') or ''))
    table.insert(entry.paths, table.concat(chain, ' > '))
  end)

  local out = {}

  for id, entry in pairs(seen) do
    local versions = vim.tbl_keys(entry.versions)

    if #versions > 1 then
      table.sort(versions, function(x, y)
        return require('java-tools.core.version').compare(x, y) < 0
      end)
      table.insert(out, { id = id, versions = versions, winner = entry.winner, paths = entry.paths })
    end
  end

  table.sort(out, function(x, y)
    return x.id < y.id
  end)

  return out
end

return M
