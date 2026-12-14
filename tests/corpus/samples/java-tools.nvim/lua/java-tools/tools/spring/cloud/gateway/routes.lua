---@mod java-tools.tools.spring.cloud.gateway.routes gateway routes of a config file
---
---@brief [[
---Reads the routes of a gateway from walked config lines, short form
---(`- Path=/orders/**`) and long form (`- name: Path` with `args`) alike, and works
---out the path each route forwards to its service.
---@brief ]]

local endpoints = require('java-tools.tools.spring.cloud.endpoints')

local M = {}

-- Spring Cloud Gateway 4 moved the server routes under `server.webflux` / `server.webmvc`.
local ROUTE_PREFIXES = {
  'spring.cloud.gateway.routes',
  'spring.cloud.gateway.server.webflux.routes',
  'spring.cloud.gateway.server.webmvc.routes',
}

---@class java-tools.cloud.RouteField
---@field route string Key of the route, like `spring.cloud.gateway.routes[0]`.
---@field field string uri, id, predicates, filters, ...
---@field item? integer Index in predicates or filters.
---@field sub? string The part after the item, like `args.name`.

---Splits a config key that belongs to a gateway route.
---@param key string
---@return java-tools.cloud.RouteField|nil
function M.route_field(key)
  for _, prefix in ipairs(ROUTE_PREFIXES) do
    if vim.startswith(key, prefix .. '[') then
      local route, rest = key:match('^(' .. vim.pesc(prefix) .. '%[%d+%])%.?(.*)$')

      if route and rest ~= '' then
        local field, item, sub = rest:match('^(%w+)%[(%d+)%]%.?(.*)$')

        if field then
          return { route = route, field = field, item = tonumber(item), sub = sub ~= '' and sub or nil }
        end

        return { route = route, field = rest }
      end
    end
  end
end

---@class java-tools.cloud.Route
---@field key string
---@field row integer
---@field id? string
---@field uri? string
---@field uri_row? integer
---@field uri_col? integer
---@field predicates { value: string, row: integer, col: integer }[]
---@field filters { value: string, row: integer, col: integer }[]

---Routes of a config file, in order.
---@param lines java-tools.cloud.ConfigLine[]
---@return java-tools.cloud.Route[]
function M.routes(lines)
  local out, by_key = {}, {}

  for _, l in ipairs(lines) do
    local f = M.route_field(l.key)

    if f then
      local r = by_key[f.route]

      if not r then
        r = { key = f.route, row = l.row, predicates = {}, filters = {} }
        by_key[f.route] = r
        table.insert(out, r)
      end

      if f.field == 'id' then
        r.id = l.value
      elseif f.field == 'uri' and l.value then
        r.uri, r.uri_row, r.uri_col = l.value, l.row, l.value_col
      elseif (f.field == 'predicates' or f.field == 'filters') and f.item and l.value then
        local list = r[f.field]

        -- Long form: `- name: Path` and `args: { patterns: /x/** }`.
        if f.sub == 'name' then
          list[f.item + 1] = { value = l.value, row = l.row, col = l.value_col }
        elseif f.sub and f.sub:match('^args%.') and list[f.item + 1] then
          local entry = list[f.item + 1]
          entry.value = entry.value .. (entry.value:find('=', 1, true) and ',' or '=') .. l.value
        elseif not f.sub then
          list[f.item + 1] = { value = l.value, row = l.row, col = l.value_col }
        end
      end
    end
  end

  return out
end

---Paths a route forwards, from its Path= predicates and StripPrefix / PrefixPath
---filters. Nil when a filter rewrites the path in a way that can't be followed.
---@param route java-tools.cloud.Route
---@return string[]|nil
function M.forwarded_paths(route)
  local strip, prefix = 0, nil

  for _, f in pairs(route.filters) do
    local name, args = f.value:match('^(%w+)=?(.*)$')

    if name == 'StripPrefix' then
      strip = tonumber(args:match('%d+')) or 1
    elseif name == 'PrefixPath' then
      prefix = vim.trim(args)
    elseif name == 'RewritePath' or name == 'SetPath' or name == 'RedirectTo' then
      return nil
    end
  end

  local out = {}

  for _, p in pairs(route.predicates) do
    local patterns = p.value:match('^Path=(.*)$')

    for pattern in (patterns or ''):gmatch('[^,]+') do
      pattern = vim.trim(pattern)
      local segs = {}

      for seg in pattern:gmatch('[^/]+') do
        table.insert(segs, seg)
      end

      local kept = table.concat(segs, '/', math.min(strip + 1, #segs + 1))
      table.insert(out, endpoints.join(prefix, '/' .. kept))
    end
  end

  return out
end

---The route field and config line under the cursor, or nil.
return M
