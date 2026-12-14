---@mod java-tools.tools.jvm.heap heap sizes
---
---@brief [[
---Reads the heap size out of `GC.heap_info` (Java 9 and newer) or the flags of the JVM, and
---writes byte counts the way people read them. A heap dump pauses the app and the file is about
---the size of the heap, so the size is shown before one.
---@brief ]]

local M = {}

local UNIT = { K = 1024, M = 1024 ^ 2, G = 1024 ^ 3 }

---@param n number
---@return string
function M.human(n)
  if n >= UNIT.G then
    return ('%.1f GB'):format(n / UNIT.G)
  elseif n >= UNIT.M then
    return ('%.1f MB'):format(n / UNIT.M)
  elseif n >= UNIT.K then
    return ('%.1f KB'):format(n / UNIT.K)
  end

  return ('%d B'):format(n)
end

---@param n string|number
---@param unit string
---@return number
local function bytes(n, unit)
  return tonumber((tostring(n):gsub(',', ''))) * UNIT[unit]
end

---Used and committed heap of a `GC.heap_info` report: G1, Serial, Parallel, ZGC and Shenandoah.
---Metaspace is not part of the heap and is left out. Newer G1 reports give the reserved size too,
---as `max`.
---@param text string
---@return { used: number, total: number, max?: number }|nil
function M.parse_info(text)
  local used, total = 0, 0
  local max

  local r, ru, c, cu, g, gu =
    text:match('total reserved ([%d,]+)([KMG]), committed ([%d,]+)([KMG]), used ([%d,]+)([KMG])')

  if r then
    max, total, used = bytes(r, ru), bytes(c, cu), bytes(g, gu)
  end

  for t, tu, u, uu in text:gmatch('total ([%d,]+)([KMG]), used ([%d,]+)([KMG])') do
    total, used = total + bytes(t, tu), used + bytes(u, uu)
  end

  local zu, zuu, zc, zcu = text:match('ZHeap%s+used ([%d,]+)([KMG]), capacity ([%d,]+)([KMG])')

  if zu then
    total, used = bytes(zc, zcu), bytes(zu, zuu)
  end

  local sc, scu, su, suu = text:match('([%d,]+)([KMG]) committed, ([%d,]+)([KMG]) used')

  if sc and total == 0 then
    total, used = bytes(sc, scu), bytes(su, suu)
  end

  return total > 0 and { used = used, total = total, max = max } or nil
end

---The `-XX:MaxHeapSize` of a `VM.flags` report.
---@param text string
---@return number|nil
function M.max_from_flags(text)
  local n = text:match('%-XX:MaxHeapSize=(%d+)')

  return n and tonumber(n) or nil
end

---Says what the heap holds, for the question before a dump.
---@param info { used: number, total: number }|nil
---@param max number|nil
---@return string
function M.describe(info, max)
  if info then
    return ('The heap uses %s of %s.'):format(M.human(info.used), M.human(info.total))
  elseif max then
    return ('The heap can grow to %s.'):format(M.human(max))
  end

  return "The heap size isn't known."
end

return M
