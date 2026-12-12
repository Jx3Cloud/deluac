function chunks(next_batch, limit, visit)
  local total = 0
  repeat
    local batch = next_batch()
    if not batch then break end
    local more = false
    for index, item in ipairs(batch) do
      more = index == limit
      visit(item)
      total = total + 1
    end
  until not more
  return total
end

function probe(source, start, limit)
  source:log(start)
  do
    local err
    local ok = true
    local step = 1
    while step < start do
      ok, err = source:wait(step)
      if not ok then source:log(err) end
      step = math.min(step * 2, start)
    end
  end
  if start > 0 then
    local pos = start + 1
    local left = limit
    while source.last >= pos and left > 0 do
      if source:get(pos) then break end
      pos = pos + 1
      left = left - 1
    end
    source:log(pos)
    return nil, "done"
  end
end

function pick(context, name)
  do
    local enabled = {}
    for _, key in ipairs(context.keys) do
      enabled[key] = true
    end
    context.enabled = enabled
  end
  if context.enabled[name] then
    local items = context.items
    local found = false
    for _, item in ipairs(items) do
      if item.name == name then
        found = true
        break
      end
    end
    if not found then table.insert(items, {name = name}) end
  end
  return #context.items
end

function pick_reusing_local(context, name)
  local enabled = {}
  for _, key in ipairs(context.keys) do
    enabled[key] = true
  end
  context.enabled = enabled
  if context.enabled[name] then
    enabled = context.items
    local found = false
    for _, item in ipairs(enabled) do
      if item.name == name then
        found = true
        break
      end
    end
    if not found then table.insert(enabled, {name = name}) end
  end
  return #context.items
end
