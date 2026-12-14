---@mod java-tools.tools.gradle.tree `gradle dependencies` parsing
---
---@brief [[
---Turns `gradle dependencies --configuration X` output into nodes, with requested
---and selected versions, so version bumps (`1.2 -> 1.5`), constraints `(c)` and
---failures show up.
---@brief ]]

local M = {}

---@class java-tools.GradleDepNode
---@field g string
---@field a string
---@field requested string|nil
---@field v string|nil selected version
---@field project string|nil `project :lib`
---@field repeated boolean `(*)`
---@field constraint boolean `(c)`
---@field failed boolean
---@field children java-tools.GradleDepNode[]
---@field depth integer

---@param s string the text after `+--- `
---@return java-tools.GradleDepNode|nil
function M.entry(s)
  local node = { children = {}, repeated = false, constraint = false, failed = false, depth = 0 }

  if s:find(' FAILED$') then
    node.failed = true
    s = s:gsub(' FAILED$', '')
  end

  if s:find(' %(%*%)$') then
    node.repeated = true
    s = s:gsub(' %(%*%)$', '')
  end

  if s:find(' %(c%)$') then
    node.constraint = true
    s = s:gsub(' %(c%)$', '')
  end

  s = s:gsub(' %(n%)$', '')

  local proj = s:match('^project (%S+)')

  if proj then
    node.project = proj
    node.g, node.a = 'project', proj
    return node
  end

  local coord, selected = s:match('^(%S+)%s+%->%s+(%S+)')
  coord = coord or s:match('^(%S+)')

  if not coord then
    return nil
  end

  local p = vim.split(coord, ':', { plain = true })

  if #p < 2 then
    return nil
  end

  node.g, node.a = p[1], p[2]
  node.requested = p[3]

  -- `g:a:1.0 -> project :lib` is an included build standing in for the artifact.
  local substitute = s:match('%->%s+project (%S+)')

  if substitute then
    node.project = substitute
    return node
  end

  node.v = selected or p[3]

  return node
end

---@param lines string[]
---@return table<string, java-tools.GradleDepNode[]> roots by configuration
function M.parse(lines)
  local out = {}
  local conf
  local stack = {}

  for _, line in ipairs(lines) do
    local name = line:match('^(%w+) %- ')

    if name then
      conf = name
      out[conf] = {}
      stack = {}
    elseif conf then
      local prefix, rest = line:match('^([| ]*)[+\\]%-%-%- (.+)$')

      if prefix then
        local depth = #prefix / 5
        local node = M.entry(rest)

        if node then
          node.depth = depth

          if depth == 0 then
            table.insert(out[conf], node)
          elseif stack[depth - 1] then
            table.insert(stack[depth - 1].children, node)
          end

          stack[depth] = node

          for d = depth + 1, #stack do
            stack[d] = nil
          end
        end
      elseif line == '' then
        conf = nil
      end
    end
  end

  return out
end

---Artifacts whose requested versions differ, with who asks for what.
---@param roots java-tools.GradleDepNode[]
---@return { id: string, selected: string, requests: { by: string, v: string }[], failed: boolean }[]
function M.conflicts(roots)
  local seen = {}

  local function go(nodes, parent)
    for _, n in ipairs(nodes) do
      if not n.project then
        local id = n.g .. ':' .. n.a
        local e = seen[id] or { id = id, selected = n.v, requests = {}, failed = false, versions = {} }
        seen[id] = e
        e.selected = n.v or e.selected
        e.failed = e.failed or n.failed

        if n.requested then
          e.versions[n.requested] = true
          table.insert(e.requests, { by = parent, v = n.requested })
        end
      end

      go(n.children, n.project and ('project ' .. n.project) or (n.g .. ':' .. n.a))
    end
  end

  go(roots, 'build script')

  local out = {}

  for _, e in pairs(seen) do
    local versions = vim.tbl_keys(e.versions)

    if #versions > 1 or e.failed or (#versions == 1 and e.selected and versions[1] ~= e.selected) then
      e.versions = nil
      table.insert(out, e)
    end
  end

  table.sort(out, function(x, y)
    return x.id < y.id
  end)

  return out
end

---Splits the output of several `dependencies` tasks by the project each one reports.
---@param lines string[]
---@return table<string, string[]> lines by project path, '' for the root project
function M.split_projects(lines)
  local out, current = {}, nil

  for _, line in ipairs(lines) do
    local path = line:match("^Project '(:[^']+)'")

    if path or line:match("^Root project '") then
      current = path or ''
      out[current] = {}
    elseif current then
      table.insert(out[current], line)
    end
  end

  return out
end

return M
