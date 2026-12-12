function FormatRow(row)
  local label = row.name
  local left, right
  local key = label .. ":" .. row.y
  if row.active then
    left = key
    right = row.x
  else
    left = row.y
  end
  return left, right, key
end

function Collapse(text)
  while true do
    local count
    text, count = text:gsub("  ", " ")
    if count == 0 then break end
  end
  return "[" .. text .. "]"
end

function Snapshots(rows)
  local result = {}
  for _, row in ipairs(rows) do
    if row ~= "" then
      local id, name, suffix = row:match("(%d+):(%a+):(.*)")
      if id then
        result[name] = {suffix, function() return id end}
      end
    end
  end
  return result
end

function Arguments(f, count)
  return f(nil, nil, count)
end
