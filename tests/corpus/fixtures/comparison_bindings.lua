function consume(queue, limit)
  while (queue:peek() or 1000) < limit do
    local key = queue:pop()
    if key then
      queue.last = key
    end
  end
end

function select_label(row)
  local show = row.active and row.kind ~= "none"
  local label = (show and "+" or "-") .. row.kind
  return label
end

function choose_value(row)
  local item
  if row and row.data then
    item = row.data.name or row.data.id
    row.data = item
  end
end

function compare_size(row)
  if 0 < row[2] or row.flag then
    return "big"
  end
  return "small"
end

function switch(row)
  local ignore = false
  ignore = ignore or row.disabled
  ignore = ignore or row.hidden
  if ignore then return "skip" end
  return "ok"
end

function total(items)
  local sum = 0
  for _, item in ipairs(items) do
    local left, right = item[1], item[2]
    left = left or right
    sum = sum + left
  end
  return sum
end

function retrieve(callback, default)
  local result
  local value, err = callback()
  if err then
    result = err
  else
    result = default(value)
  end
  return result
end

function walk(items, row)
  local seen, pending = {}, {row}
  while true do
    local key = row.select(pending[1].choice or "stop", row.other)
    if not key or seen[key] or not items[key] then break end
    seen[key] = true
    row.merge(pending, items[key])
  end
  return seen
end

function choose_bounds(value, flag)
  local a, b
  if flag then
    local active = value < 4
    a, b = active and 0 or 1, 0
  else
    local active = value < 3
    a, b = 0, active and 0 or 1
  end
  return a,b
end

function get_match(scan, step)
  return function(found, value)
    while true do
      found, value = scan()
      if found or not step then
        break
      elseif step then
        step()
      end
    end
    return value
  end
end
