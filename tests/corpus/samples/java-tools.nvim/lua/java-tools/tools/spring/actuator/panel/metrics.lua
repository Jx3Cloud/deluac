---@mod java-tools.tools.spring.actuator.panel.metrics Actuator metrics view
---
---@brief [[
---The metrics view: heap, threads, GC, CPU, uptime and HTTP requests, with sparklines of
---recent values.
---@brief ]]

local client = require('java-tools.tools.spring.actuator.client')
local panel = require('java-tools.tools.spring.actuator.panel.state')

local draw = panel.draw
local state = panel.state

local M = {}

---@param bytes number|nil
---@return string
local function mb(bytes)
  if not bytes then
    return '?'
  end

  return ('%.1f MB'):format(bytes / 1048576)
end

---@param secs number|nil
---@return string
local function duration(secs)
  if not secs then
    return '?'
  end

  secs = math.floor(secs)

  return ('%dh %02dm %02ds'):format(secs / 3600, secs % 3600 / 60, secs % 60)
end

---A value of a metric body by statistic name.
---@param body table|nil
---@param stat? string
---@return number|nil
local function stat_of(body, stat)
  for _, m in ipairs(body and body.measurements or {}) do
    if m.statistic == (stat or 'VALUE') then
      return m.value
    end
  end
end

---A tiny sparkline of recent values.
---@param key string
---@param value number|nil
---@return string
local function spark(key, value)
  local h = state.history[key] or {}

  if value then
    table.insert(h, value)

    if #h > 30 then
      table.remove(h, 1)
    end
  end

  state.history[key] = h

  local max = 0

  for _, v in ipairs(h) do
    max = math.max(max, v)
  end

  local bars = { '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█' }
  local out = {}

  for _, v in ipairs(h) do
    table.insert(out, bars[max > 0 and math.max(1, math.ceil(v / max * 8)) or 1])
  end

  return table.concat(out)
end

local METRICS = {
  { key = 'heap_used', path = '/metrics/jvm.memory.used?tag=area:heap' },
  { key = 'heap_max', path = '/metrics/jvm.memory.max?tag=area:heap' },
  { key = 'heap_committed', path = '/metrics/jvm.memory.committed?tag=area:heap' },
  { key = 'nonheap_used', path = '/metrics/jvm.memory.used?tag=area:nonheap' },
  { key = 'threads', path = '/metrics/jvm.threads.live' },
  { key = 'threads_peak', path = '/metrics/jvm.threads.peak' },
  { key = 'gc', path = '/metrics/jvm.gc.pause' },
  { key = 'cpu', path = '/metrics/process.cpu.usage' },
  { key = 'sys_cpu', path = '/metrics/system.cpu.usage' },
  { key = 'uptime', path = '/metrics/process.uptime' },
  { key = 'http', path = '/metrics/http.server.requests' },
  { key = 'classes', path = '/metrics/jvm.classes.loaded' },
  { key = 'db', path = '/metrics/hikaricp.connections.active' },
}

function M.render()
  local paths = vim.tbl_map(function(m)
    return m.path
  end, METRICS)

  client.get_many(state.port, paths, function(res, err)
    if state.view ~= 'metrics' then
      return
    end

    if not res then
      state.last_error = err
      draw {}
      return
    end

    local v = {}

    for i, m in ipairs(METRICS) do
      local r = res[i]

      if r and r.code == 200 then
        v[m.key] = r.body
      elseif r and (r.code == 401 or r.code == 403) then
        state.last_error = ('HTTP %d: the actuator needs credentials. Set tools.actuator.user and password.'):format(
          r.code
        )
      elseif r and r.code == 404 and m.key == 'heap_used' then
        state.last_error = 'Metrics are not exposed over HTTP. Add management.endpoints.web.exposure.include=* to '
          .. 'application.properties, then restart the app.'
      end
    end

    if v.heap_used then
      state.last_error = nil
    end

    local heap = stat_of(v.heap_used)
    local heap_max = stat_of(v.heap_max)
    local cpu = stat_of(v.cpu)
    local reqs = stat_of(v.http, 'COUNT')
    local req_time = stat_of(v.http, 'TOTAL_TIME')
    local lines = {
      ('Heap        %-12s of %-12s committed %-10s %s'):format(
        mb(heap),
        heap_max and heap_max > 0 and mb(heap_max) or 'no limit',
        mb(stat_of(v.heap_committed)),
        spark('heap', heap)
      ),
      ('Non-heap    %s'):format(mb(stat_of(v.nonheap_used))),
      ('Threads     %s live, %s peak   %s'):format(
        stat_of(v.threads) or '?',
        stat_of(v.threads_peak) or '?',
        spark('threads', stat_of(v.threads))
      ),
      ('GC pauses   %s, %.0f ms total, %.0f ms max'):format(
        stat_of(v.gc, 'COUNT') or 0,
        (stat_of(v.gc, 'TOTAL_TIME') or 0) * 1000,
        (stat_of(v.gc, 'MAX') or 0) * 1000
      ),
      ('CPU         process %.1f%%  system %.1f%%   %s'):format(
        (cpu or 0) * 100,
        (stat_of(v.sys_cpu) or 0) * 100,
        spark('cpu', cpu)
      ),
      ('Classes     %s loaded'):format(stat_of(v.classes) or '?'),
      ('Uptime      %s'):format(duration(stat_of(v.uptime))),
      ('HTTP        %s requests, %.1f ms average, %.0f ms max'):format(
        reqs or 0,
        reqs and reqs > 0 and (req_time or 0) / reqs * 1000 or 0,
        (stat_of(v.http, 'MAX') or 0) * 1000
      ),
    }

    if v.db then
      table.insert(lines, ('DB pool     %s active connections'):format(stat_of(v.db) or '?'))
    end

    local hls = {}

    for i in ipairs(lines) do
      table.insert(hls, { i - 1, 0, 11, 'Identifier' })
    end

    draw(lines, hls)
  end)
end

return M
