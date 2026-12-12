function History(items, stop)
  local callbacks = {}
  local index = 1
  repeat
    local item = items[index]
    callbacks[index] = function() return item end
    index = index + 1
  until index > #items or stop
  return callbacks
end

function WritePair(out, fetch)
  do
    local left, right = fetch(out)
    out.left, out.right = left, right
  end
  if out.ready then return out.left end
  return out.right
end

function WriteOnce(out, fetch)
  do
    local item
    item = fetch(out)
    out.item = item
  end
  return out.item
end

function Scan(iter, emit, ...)
  local previous, spare, last
  for key, value in iter, ... do
    emit(previous, key, value)
  end
  return last
end

function Build(row)
  local result = {{row.key, value = 1}, {row.key, value = 2}}
  row.out = result
  return row
end
