function Names(rows)
  local list
  do
    local temp, n = {}, 1
    for _, row in ipairs(rows) do
      temp[n] = row.name
      n = n + 1
    end
    list = temp
  end
  if not next(list) then return "empty" end
  return table.concat(list, ",")
end

function Mask(item)
  local enabled
  do
    local child = item.child
    if child then
      child = child.next
      if child and child.enabled then enabled = true end
    end
  end
  local key = item.data.name
  local title = item.data.title
  return key, title, enabled
end

function Message(item)
  local ok
  do
    local child = item.child
    if child and child.enabled then ok = true end
  end
  local key = "id:" .. item.id
  local extra = item.extra
  return key, extra, ok
end

function Update(cache, key)
  local item = cache.data[key]
  if item then return item end
  cache:fill(key)
  item = cache.data[key]
  if item then return item end
end

function Box(rows, out)
  local results = rows.list
  do
    local temp = {}
    local n = 1
    for i = 1, #results do
      temp[n] = results[i]
      n = n + 1
    end
    results = temp
  end
  out.read = function(i) return results[i] end
  return results
end

function Pick(kind, input)
  local left, right
  do
    local child = input:get()
    left, right = child.first, child.second
  end
  if kind.left then
    return input:accept(left)
  else
    return input:accept(right)
  end
end

function Publish(rows)
  local list
  do
    local temp = {}
    for i, row in ipairs(rows) do
      temp[i] = row.name
    end
    list = temp
  end
  state.output.current = list
end
