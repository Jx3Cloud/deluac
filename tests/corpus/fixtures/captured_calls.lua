function Factory(make, source)
  local handle = make(source, {
    name = source.name or "default",
    read = function() return source.value end
  })
  local describe = function() return handle.name, handle.read() end
  return describe
end

function Dispatch(items, later)
  local data = items()
  if #data.values == 0 then
    later(function() return data end)
    return true
  end
  local next_value = data.values[1]
  return later(function() return next_value end)
end

function Forward(test, later)
  if test() then
    return later(function() return test end)
  end
  local value = later(function() return false end)
  return function() return value end
end

function CollectRows(rows, select_row, read, note)
  local out = {}
  for i = 1, #rows do
    local row = rows[i]
    local ok, id = select_row(read(row))
    if ok then
      local n = note(row)
      local label = row.name
      out[id] = function() return label, id, n end
      if row.last then return out end
    end
  end
  return out
end

function IndexRows(rows, select_row, read, note)
  local out = {}
  for _, row in ipairs(rows) do
    local ok, id = select_row(read(row))
    if ok then
      local n = note(row)
      out[id] = function() return n, id end
    end
  end
  return out
end

function FilterRows(rows, select_row, read, fmt)
  for i = #rows, 1, -1 do
    local row = rows[i]
    local ok, id = select_row(read(row))
    if ok then
      local key = fmt(row)
      local found = probe(function() return key, id end)
      if found then return row end
    end
  end
end
