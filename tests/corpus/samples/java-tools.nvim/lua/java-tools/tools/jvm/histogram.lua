---@mod java-tools.tools.jvm.histogram class histogram
---
---@brief [[
---Turns the output of `jcmd <pid> GC.class_histogram` into a table of the classes that hold the
---most memory, with readable names: `byte[]` for `[B` and no module suffix.
---@brief ]]

local heap = require('java-tools.tools.jvm.heap')

local M = {}

local PRIMITIVE =
  { B = 'byte', C = 'char', D = 'double', F = 'float', I = 'int', J = 'long', S = 'short', Z = 'boolean' }

---`[B` as `byte[]`, `[[Ljava.lang.String;` as `java.lang.String[][]`, and `(java.base@21)` dropped.
---@param raw string
---@return string
function M.class_name(raw)
  local name = raw:gsub('%s*%b()%s*$', '')
  local dims, rest = name:match('^(%[+)(.+)$')

  if not dims then
    return name
  end

  local object = rest:match('^L(.+);$')

  return (object or PRIMITIVE[rest] or rest) .. ('[]'):rep(#dims)
end

---@class java-tools.jvm.Histogram
---@field rows { name: string, instances: integer, bytes: integer }[] Biggest first.
---@field classes integer
---@field instances integer
---@field bytes integer

---@param text string
---@return java-tools.jvm.Histogram|nil
function M.parse(text)
  local rows, total_instances, total_bytes = {}, nil, nil

  for line in text:gmatch('[^\r\n]+') do
    local instances, size, name = line:match('^%s*%d+:%s+(%d+)%s+(%d+)%s+(.-)%s*$')

    if instances then
      table.insert(rows, { name = M.class_name(name), instances = tonumber(instances), bytes = tonumber(size) })
    else
      local ti, tb = line:match('^Total%s+(%d+)%s+(%d+)')
      total_instances, total_bytes = ti and tonumber(ti) or total_instances, tb and tonumber(tb) or total_bytes
    end
  end

  if #rows == 0 then
    return nil
  end

  table.sort(rows, function(a, b)
    return a.bytes > b.bytes
  end)

  local instances, size = 0, 0

  for _, r in ipairs(rows) do
    instances, size = instances + r.instances, size + r.bytes
  end

  return { rows = rows, classes = #rows, instances = total_instances or instances, bytes = total_bytes or size }
end

---@param n integer
---@return string
local function grouped(n)
  local s = tostring(n)

  while true do
    local out, replaced = s:gsub('^(-?%d+)(%d%d%d)', '%1,%2')
    s = out

    if replaced == 0 then
      return s
    end
  end
end

---The top `limit` classes as table lines.
---@param histogram java-tools.jvm.Histogram
---@param pid integer
---@param limit? integer Default 50.
---@return string[]
function M.lines(histogram, pid, limit)
  limit = math.min(limit or 50, histogram.classes)

  local out = {
    ('Top %d of %d classes of pid %d: %s in %s objects'):format(
      limit,
      histogram.classes,
      pid,
      heap.human(histogram.bytes),
      grouped(histogram.instances)
    ),
    '',
    ('%4s  %14s  %10s  %s'):format('#', 'Instances', 'Size', 'Class'),
  }

  for i = 1, limit do
    local r = histogram.rows[i]
    table.insert(out, ('%4d  %14s  %10s  %s'):format(i, grouped(r.instances), heap.human(r.bytes), r.name))
  end

  return out
end

return M
