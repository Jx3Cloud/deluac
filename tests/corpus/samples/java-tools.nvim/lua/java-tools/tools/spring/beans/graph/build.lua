---@mod java-tools.tools.spring.beans.graph.build Bean graph builder
---
---@brief [[
---Builds the graph of a project model: its beans, the places that ask for a bean, and
---the lookups by type and file. The result is kept for as long as the model lives, so
---a new index generation builds a new graph.
---@brief ]]

local conditions = require('java-tools.tools.spring.beans.conditions')
local place = require('java-tools.java.index.place')
local scanner = require('java-tools.java.scanner')
local util = require('java-tools.core.util')
local points = require('java-tools.tools.spring.beans.graph.points')
local scope = require('java-tools.tools.spring.beans.graph.scope')

local M = {}

local STEREOTYPES = {
  Component = true,
  Service = true,
  Repository = true,
  Controller = true,
  RestController = true,
  Configuration = true,
  ControllerAdvice = true,
  RestControllerAdvice = true,
}

local cache = setmetatable({}, { __mode = 'k' }) ---@type table<table, java-tools.spring.Graph>

---Builds the graph of a model, once per model.
---@param model java-tools.index.Model
---@return java-tools.spring.Graph
function M.of(model)
  if cache[model] then
    return cache[model]
  end

  local graph = { beans = {}, points = {}, bases = scope.scan_bases(model) }
  local listed = {}

  for _, b in ipairs(model.beans) do
    -- A Spring Data interface marked @Repository is listed twice: once as a repository,
    -- once from its annotation. It is one bean.
    local key = b.type .. '@' .. b.path .. '@' .. (b.kind == 'Bean' and b.row or '')

    if listed[key] then
      goto continue
    end

    listed[key] = true

    local bean = place.at({
      name = b.name,
      type = b.type,
      kind = b.kind,
      path = b.path,
      primary = false,
      qualifiers = { [b.name] = true },
      scanned = true,
      conditions = conditions.of {},
    }, b.at)

    local file = model.files[b.path]

    if b.kind == 'Bean' then
      -- A @Bean method: the declaring class must itself be a configuration bean.
      for _, t in ipairs(file and file.all_types or {}) do
        for _, m in ipairs(t.methods) do
          if m.row == b.row and scanner.find(m.annotations, 'Bean') then
            bean.primary = scanner.find(m.annotations, 'Primary') ~= nil
            bean.conditions = conditions.of(m.annotations, t.annotations)
            local q = points.qualifier_of(m.annotations)

            if q then
              bean.qualifiers[q] = true
            end

            for _, p in ipairs(m.params) do
              if not points.is_value(p.annotations) then
                local point = {
                  owner = t.name,
                  path = b.path,
                  name = p.name,
                  qualifier = points.qualifier_of(p.annotations),
                  how = 'bean-method',
                  method = m,
                }
                points.shape(place.at(point, m), p.type)
                table.insert(graph.points, point)
              end
            end
          end
        end
      end
    else
      local entry = scope.entry_of(model, b.type, b.path)

      if entry then
        bean.class = entry.type
        bean.primary = scanner.find(entry.type.annotations, 'Primary') ~= nil
        bean.conditions = conditions.of(entry.type.annotations)
        local q = points.qualifier_of(entry.type.annotations)

        if q then
          bean.qualifiers[q] = true
        end

        if b.kind ~= 'Repository' or entry.type.kind == 'class' then
          bean.scanned = scope.in_scan(graph.bases, entry.file.package)
          vim.list_extend(graph.points, points.class_points(entry.type, b.path))
        end
      end
    end

    bean.provides = scope.supertypes(model, b.type)
    table.insert(graph.beans, bean)

    ::continue::
  end

  -- Beans the index doesn't list: generated mappers, HTTP client proxies, and classes
  -- marked with the project's own stereotype annotations.
  local known = {}

  for _, b in ipairs(graph.beans) do
    known[b.type .. '@' .. b.path] = true
  end

  local stereotypes = vim.deepcopy(STEREOTYPES)

  for _, list in pairs(model.types) do
    for _, entry in ipairs(list) do
      if entry.type.kind == 'annotation' and scanner.find_any(entry.type.annotations, vim.tbl_keys(STEREOTYPES)) then
        stereotypes[entry.type.name] = true
      end
    end
  end

  for name, list in pairs(model.types) do
    for _, entry in ipairs(list) do
      local t = entry.type
      local proxied = scanner.find_any(t.annotations, { 'Mapper', 'FeignClient', 'HttpExchange' })
      local custom = false

      for _, a in ipairs(t.annotations) do
        if stereotypes[a.name] and not STEREOTYPES[a.name] then
          custom = true
        end
      end

      if (proxied or custom) and not known[name .. '@' .. entry.path] then
        table.insert(
          graph.beans,
          place.at({
            name = util.lower_first(name),
            type = name,
            kind = proxied and proxied.name or 'Component',
            path = entry.path,
            primary = scanner.find(t.annotations, 'Primary') ~= nil,
            qualifiers = { [util.lower_first(name)] = true },
            scanned = true,
            class = t.kind == 'class' and t or nil,
            provides = scope.supertypes(model, name),
            conditions = conditions.of(t.annotations),
          }, t)
        )

        if custom and t.kind == 'class' then
          vim.list_extend(graph.points, points.class_points(t, entry.path))
        end
      end
    end
  end

  -- @ConfigurationProperties classes are beans once enabled or scanned.
  for _, cp in ipairs(model.config_props) do
    table.insert(
      graph.beans,
      place.at({
        name = util.lower_first(cp.type.name),
        type = cp.type.name,
        kind = 'ConfigurationProperties',
        path = cp.path,
        primary = false,
        qualifiers = {},
        scanned = true,
        provides = scope.supertypes(model, cp.type.name),
        conditions = conditions.of(cp.type.annotations),
      }, cp.type)
    )
  end

  graph.providers, graph.by_path = {}, {}

  for _, b in ipairs(graph.beans) do
    for simple in pairs(b.provides) do
      graph.providers[simple] = graph.providers[simple] or {}
      table.insert(graph.providers[simple], b)
    end

    graph.by_path[b.path] = graph.by_path[b.path] or {}
    table.insert(graph.by_path[b.path], b)
  end

  cache[model] = graph

  return graph
end

return M
