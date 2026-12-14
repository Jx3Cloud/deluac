---@mod java-tools.tools.spring.beans.inspect bean wiring checks
---
---@brief [[
---Flags injection points Spring can't satisfy, before the app fails to start:
---
---  - no bean of a type the project declares
---  - several candidates and nothing to choose between them (@Primary, @Qualifier
---    or a parameter named like one of them)
---  - a @Qualifier naming no bean of that type
---  - beans that need each other through their constructors
---
---Beans limited to profiles or property values are judged in each combination
---where the injecting bean exists, see |java-tools.tools.spring.beans.conditions|.
---
---Library types are never flagged, since their beans come from auto-configuration.
---@brief ]]

local conditions = require('java-tools.tools.spring.beans.conditions')
local graph_mod = require('java-tools.tools.spring.beans.graph')
local util = require('java-tools.core.util')

local M = {}

---Where a parameter or field name sits in the buffer, for an exact underline.
---@param lines string[]
---@param point java-tools.spring.Point
---@return integer row, integer col, integer len
function M.position(lines, point)
  if point.field then
    local line = lines[point.field.row + 1] or ''
    local s = line:find('%f[%w_]' .. util.pesc(point.name) .. '%f[^%w_]')
    return point.field.row, s and (s - 1) or point.field.col, #point.name
  end

  -- A parameter: its name inside the signature, which may span a few lines.
  for r = point.row, math.min(point.row + 12, #lines - 1) do
    local line = lines[r + 1] or ''
    local s = line:find('[%s,(]' .. util.pesc(point.name) .. '%s*[,)]')

    if s then
      return r, s, #point.name
    end
  end

  return point.row, point.col, #point.name
end

---Why a type has no bean: an implementation exists but isn't one, or none exists.
---@param model java-tools.index.Model
---@param graph java-tools.spring.Graph
---@param simple string
---@return string
local function missing_reason(model, graph, simple)
  for name, list in pairs(model.types) do
    for _, entry in ipairs(list) do
      local kind = entry.type.kind

      if kind == 'class' and not entry.type.modifiers.abstract and graph_mod.supertypes(model, name)[simple] then
        for _, b in ipairs(graph.beans) do
          if b.type == name and not b.scanned then
            return ('%s is a bean, but outside the packages component scan covers'):format(name)
          end
        end

        return ('%s %s it but is not a bean. Mark it @Service or @Component.'):format(
          name,
          name == simple and 'is' or 'implements'
        )
      end
    end
  end

  return 'Nothing in the project implements it. Add an implementation or a @Bean method.'
end

---@param d table
---@param lines string[]
---@param point java-tools.spring.Point
---@param severity integer
---@param message string
---@param code string
local function push(d, lines, point, severity, message, code)
  local row, col, len = M.position(lines, point)
  table.insert(d, { row = row, col = col, end_col = col + len, severity = severity, message = message, code = code })
end

---@param cands java-tools.spring.Bean[]
---@return string
local function names_of(cands)
  return table.concat(
    vim.tbl_map(function(b)
      return b.name
    end, cands),
    ', '
  )
end

---` with profile dev`, or nothing when no condition is involved.
---@param s java-tools.spring.Scenario
---@return string
local function when(s)
  local text = conditions.describe(s)
  return text ~= '' and (' ' .. text) or ''
end

---What's wrong with a point whose candidates exist, judging each combination of
---profiles and properties where the injecting bean exists.
---@param graph java-tools.spring.Graph
---@param point java-tools.spring.Point
---@param cands java-tools.spring.Bean[]
---@param bean java-tools.spring.Bean|nil the pick when conditions are ignored
---@return { severity: integer, message: string, code: string }|nil
function M.conditional(graph, point, cands, bean)
  local ERROR, WARN = vim.diagnostic.severity.ERROR, vim.diagnostic.severity.WARN
  local owner = graph_mod.owner(graph, point)
  local limited = owner and conditions.limited(owner.conditions)

  for _, b in ipairs(cands) do
    limited = limited or conditions.limited(b.conditions)
  end

  if not limited then
    if bean then
      return nil
    end

    return {
      severity = ERROR,
      code = 'spring.ambiguous',
      message = ('%d beans of type %s: %s. Add @Qualifier or mark one @Primary.'):format(
        #cands,
        point.simple,
        names_of(cands)
      ),
    }
  end

  local list = vim.tbl_map(function(b)
    return b.conditions
  end, cands)

  if owner then
    table.insert(list, owner.conditions)
  end

  local missing

  for _, s in ipairs(conditions.scenarios(list)) do
    if not owner or conditions.active(owner.conditions, s) then
      local active = vim.tbl_filter(function(b)
        return conditions.active(b.conditions, s)
      end, cands)

      -- @ConditionalOnMissingBean backs off when another candidate exists.
      local firm = vim.tbl_filter(function(b)
        return not b.conditions.backs_off
      end, active)

      if #firm > 0 then
        active = firm
      end

      if #active > 1 and not graph_mod.pick(active, point) then
        local unsure = vim.iter(active):any(function(b)
          return b.conditions.unknown
        end)

        return {
          severity = unsure and WARN or ERROR,
          code = 'spring.ambiguous',
          message = ('%d beans of type %s%s: %s. Add @Qualifier or mark one @Primary.'):format(
            #active,
            point.simple,
            when(s),
            names_of(active)
          ),
        }
      end

      if #active == 0 and not point.optional and not missing then
        missing = {
          severity = WARN,
          code = 'spring.no-bean',
          message = ('No bean of type %s%s, so the app fails to start there. %s'):format(
            point.simple,
            when(s),
            'Cover that case, or make the injection Optional or ObjectProvider.'
          ),
        }
      end
    end
  end

  return missing
end

---Diagnostics for the beans and injection points in one file.
---@param model java-tools.index.Model
---@param path string
---@param lines string[]
---@return { row: integer, col: integer, end_col: integer, severity: integer, message: string, code: string }[]
function M.file(model, path, lines)
  local graph = graph_mod.of(model)
  local d = {}
  local ERROR = vim.diagnostic.severity.ERROR

  for _, point in ipairs(graph.points) do
    if point.path == path and not point.many and graph_mod.judgeable(model, point.simple) then
      local bean, cands = graph_mod.resolve(graph, point)

      if #cands == 0 and point.qualifier then
        push(
          d,
          lines,
          point,
          ERROR,
          ("No bean named '%s' of type %s"):format(point.qualifier, point.simple),
          'spring.unknown-qualifier'
        )
      elseif #cands == 0 and not point.optional then
        push(
          d,
          lines,
          point,
          ERROR,
          ('No bean of type %s. %s'):format(point.simple, missing_reason(model, graph, point.simple)),
          'spring.no-bean'
        )
      elseif #cands > 0 then
        local finding = M.conditional(graph, point, cands, bean)

        if finding then
          push(d, lines, point, finding.severity, finding.message, finding.code)
        end
      end
    end
  end

  for _, cycle in ipairs(graph_mod.cycles(graph)) do
    for _, name in ipairs(cycle) do
      for _, b in ipairs(graph.beans) do
        if b.type == name and b.path == path and b.class then
          local loop = table.concat(cycle, ' → ') .. ' → ' .. cycle[1]
          table.insert(d, {
            row = b.row,
            col = b.col,
            end_col = b.col + #name,
            severity = ERROR,
            message = (
              "Circular dependency: %s. Spring can't build these through constructors. Break it, or inject one side "
              .. 'with @Lazy.'
            ):format(loop),
            code = 'spring.cycle',
          })
        end
      end
    end
  end

  return d
end

return M
