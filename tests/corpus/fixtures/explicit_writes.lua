function Validate(row, check)
  local ready, note = check(row)
  if not ready then
    return nil, "missing " .. note
  elseif not row.valid then
    local reason = row.reason or "unknown"
    return nil, "failed " .. reason
  end
  local ok, label = check(row.name)
  return ok, label
end

function Sum(read)
  local total = 0
  if not read then
    return nil, "stopped at " .. total
  end
  repeat
    local value, err = read()
    if err then
      return nil, err
    end
    if value then
      total = total + value
    end
  until not value
  return total
end

function MaybeName(row)
  local value
  if row then
    value = row.name
  end
  return value
end

function CopyCount(values)
  local first = values[1]
  local result = {}
  for i = 1, #values do
    result[i] = values[i]
  end
  first = result
  return #result
end

function CopyMapped(input, out, pair)
  for k, v in pairs(input) do
    local ignored
    ignored, out[k] = pair(v)
  end
  return out
end

function KeepFirst(value, ...)
  return value
end
