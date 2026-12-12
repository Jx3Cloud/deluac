function Classify(read)
  local rating = read()
  if rating <= 5 then
    rating = "low"
  else
    rating = "high"
  end
  return rating
end

function Report(row, threshold, deliver)
  local active = false
  local score = row.score
  if score >= threshold.minimum then active = true end
  deliver(active)
end

function Collect(list, visit)
  for i = 1, #list do
    local item = list[i]
    local size = item.size
    if size == 0 then
      break
    else
      visit(item)
    end
  end
end

function Continue(queue, emit)
  local paused = queue.state.paused
  if paused then return end
  local entry = queue.current
  emit(entry, queue.count)
end

function MakeReader(stream, ready)
  local status = stream:poll()
  if status ~= ready.value then return end
  local read = function() return stream:read() end
  return read
end

function Dispatch(check, pass, notify)
  do
    local enabled = check()
    if enabled then pass = true end
    if pass then notify("pass") end
  end
  notify("done")
end

function Temporary(check, notify)
  if check() then notify("active") end
  notify("done")
end
