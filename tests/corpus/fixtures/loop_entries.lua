function Aligned(a, b)
  local left, right = 1, 1
  while left <= #(a or {}) and right <= #(b or {}) do
    if a[left] == b[right] then
      left = left + 1
    end
    right = right + 1
  end
  return left, right
end

function Pump(sink, stop, keep)
  local step = 1
  local ready
  while true do
    sink[step] = step
    ready = stop(step)
    if ready or not keep(step) then break end
    step = step + 1
  end
  return step
end

function Report(sink, start, probe)
  while start() do
    local result = probe()
    if not result then break end
    sink(result)
  end
end

function Consume(state, accept)
  while state.active do
    if not accept(state) then break end
    state.count = state.count + 1
  end
  return state.count
end

function Prefix(list, limit)
  local n = 1
  while true do
    local item = list[n]
    if not item or item.rank > limit then break end
    n = n + 1
  end
  return n - 1
end
