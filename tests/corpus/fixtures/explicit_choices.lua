function SetFlag(enabled, item)
  local valid = false
  if enabled then
    valid = true
  else
    valid = item.left == item.right
  end
  return valid
end

function TestFlag(item, check)
  local matched
  if not item then
    matched = false
  else
    matched = check(item)
  end
  return matched
end

function MakeList(active, source, read)
  local output
  if active then
    output = { source, read() }
  else
    output = nil
  end
  return output
end

function Options(options)
  options = type(options) == "number" and { count = options } or options or {}
  return options
end

function Separate(row, extra)
  local value = row.first or row.second
  value = value or extra
  return value
end

function Lookup(row, t, fallback)
  local output = false
  if row then
    output = t[row.key]
    output = output or fallback
  end
  return output
end

function Wrapped(row, t)
  return (t[row.key] or "empty") .. row.key
end

function CheckLimit(start, stop)
  local found = false
  local size = stop - start
  if size < 3 then found = true end
  return found, stop
end
