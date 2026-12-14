---@mod java-tools.tools.jpa.derived.check checking derived query method names
---
---@brief [[
---Checks every property of a derived query method name against the entity.
---@brief ]]

local names = require('java-tools.tools.jpa.derived.names')
local property = require('java-tools.tools.jpa.derived.property')

local M = {}

---@class java-tools.derived.Result
---@field ok boolean
---@field subject? string
---@field problems { s: integer, e: integer, message: string }[] Offsets inside the name, 1-based.
---@field properties { s: integer, e: integer, path: java-tools.index.Attribute[] }[]

---Checks a method name. Returns nil when it is not a derived query.
---@param model java-tools.index.Model
---@param ent java-tools.index.Entity
---@param name string
---@return java-tools.derived.Result|nil
function M.run(model, ent, name)
  local subject

  for _, s in ipairs(names.SUBJECTS) do
    if name:sub(1, #s) == s and (name:sub(#s + 1, #s + 1):match('[%uB]') or name:sub(#s + 1) == '') then
      subject = s
      break
    end
  end

  if not subject then
    return nil
  end

  local by = name:find('By', #subject + 1, true)

  if not by then
    -- findAll, countAll, deleteAll... are plain repository methods.
    return nil
  end

  local res = { ok = true, subject = subject, problems = {}, properties = {} }
  local rest_start = by + 2
  local rest = name:sub(rest_start)
  local order_at = rest:find('OrderBy', 1, true)
  local criteria = order_at and rest:sub(1, order_at - 1) or rest
  local order = order_at and rest:sub(order_at + 7) or nil

  if criteria ~= '' then
    for _, part in ipairs(names.split_criteria(criteria)) do
      local prop = names.split_operator(part.text)
      local path = property.resolve(model, ent, prop)
      local s = rest_start + part.start - 1

      if path then
        res.properties[#res.properties + 1] = { s = s, e = s + #prop - 1, path = path }
      else
        res.ok = false
        res.problems[#res.problems + 1] = {
          s = s,
          e = s + #prop - 1,
          message = ("No property '%s' on %s"):format(prop:sub(1, 1):lower() .. prop:sub(2), ent.class),
        }
      end
    end
  end

  if order then
    local base = rest_start + order_at + 6

    for _, seg in ipairs(names.order_parts(order)) do
      local path = property.resolve(model, ent, seg.property)
      local s = base + seg.start - 1

      if path then
        res.properties[#res.properties + 1] = { s = s, e = s + #seg.property - 1, path = path }
      else
        res.ok = false
        res.problems[#res.problems + 1] = {
          s = s,
          e = s + #seg.property - 1,
          message = ("No property '%s' on %s to order by"):format(
            seg.property:sub(1, 1):lower() .. seg.property:sub(2),
            ent.class
          ),
        }
      end
    end
  end

  return res
end

return M
