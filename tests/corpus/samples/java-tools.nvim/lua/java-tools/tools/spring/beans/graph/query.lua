---@mod java-tools.tools.spring.beans.graph.query Bean graph queries
---
---@brief [[
---Questions about a built graph: which beans can fill a place, which one Spring picks,
---which bean owns a place, and cycles among constructor injections.
---@brief ]]

local M = {}

---Beans a point can take, before qualifiers.
---@param graph java-tools.spring.Graph
---@param point java-tools.spring.Point
---@return java-tools.spring.Bean[]
function M.candidates(graph, point)
  local out = {}

  for _, b in ipairs(graph.providers[point.simple] or {}) do
    if b.scanned then
      table.insert(out, b)
    end
  end

  if point.qualifier then
    out = vim.tbl_filter(function(b)
      return b.qualifiers[point.qualifier] == true
    end, out)
  end

  return out
end

---The bean Spring picks among candidates, when it can tell: the only one, the
---@Primary one, or the one named like the parameter.
---@param cands java-tools.spring.Bean[]
---@param point java-tools.spring.Point
---@return java-tools.spring.Bean|nil
function M.pick(cands, point)
  if #cands == 1 then
    return cands[1]
  end

  local primaries = vim.tbl_filter(function(b)
    return b.primary
  end, cands)

  if #primaries == 1 then
    return primaries[1]
  end

  for _, b in ipairs(cands) do
    if b.name == point.name then
      return b
    end
  end
end

---The bean Spring picks for a point, ignoring when beans exist.
---@param graph java-tools.spring.Graph
---@param point java-tools.spring.Point
---@return java-tools.spring.Bean|nil, java-tools.spring.Bean[] candidates
function M.resolve(graph, point)
  local cands = M.candidates(graph, point)
  return M.pick(cands, point), cands
end

---The bean that owns an injection point, when it is one.
---@param graph java-tools.spring.Graph
---@param point java-tools.spring.Point
---@return java-tools.spring.Bean|nil
function M.owner(graph, point)
  for _, b in ipairs(graph.by_path[point.path] or {}) do
    -- A @Bean method's parameters belong to the bean it makes, not its class.
    if point.how == 'bean-method' and b.kind == 'Bean' and b.row == point.row then
      return b
    elseif point.how ~= 'bean-method' and b.type == point.owner then
      return b
    end
  end
end

---Whether a type is declared in the project as something a bean could be.
---@param model java-tools.index.Model
---@param simple string
---@return boolean
function M.judgeable(model, simple)
  for _, entry in ipairs(model.types[simple] or {}) do
    local kind = entry.type.kind

    if kind == 'class' or kind == 'interface' then
      return not (model.entities[simple] or model.embeddables[simple])
    end
  end

  return false
end

---Cycles among constructor injections, as lists of bean class names.
---@param graph java-tools.spring.Graph
---@return string[][]
function M.cycles(graph)
  local edges = {} ---@type table<string, table<string, boolean>>

  for _, point in ipairs(graph.points) do
    if point.how == 'constructor' and not point.optional and not point.many then
      local bean = M.resolve(graph, point)

      if bean and bean.class and bean.type ~= point.owner then
        edges[point.owner] = edges[point.owner] or {}
        edges[point.owner][bean.type] = true
      end
    end
  end

  local cycles, seen = {}, {}
  local stack, on_stack = {}, {}

  local function visit(node)
    if on_stack[node] then
      local cycle = {}

      for i = #stack, 1, -1 do
        table.insert(cycle, 1, stack[i])

        if stack[i] == node then
          break
        end
      end

      local key = table.concat(vim.fn.sort(vim.deepcopy(cycle)), ',')

      if not seen[key] then
        seen[key] = true
        table.insert(cycles, cycle)
      end

      return
    end

    if seen['done:' .. node] then
      return
    end

    on_stack[node] = true
    table.insert(stack, node)

    for next_node in pairs(edges[node] or {}) do
      visit(next_node)
    end

    table.remove(stack)
    on_stack[node] = nil
    seen['done:' .. node] = true
  end

  for node in pairs(edges) do
    visit(node)
  end

  return cycles
end

return M
