function CopyThenCall(value, read, emit)
  local item = read()
  value = item
  emit(value)
  return value
end

function CompareThenCall(value, left, right, emit)
  local same = left == right
  value = same
  emit(value)
  return value
end

function Adjust(value, delta, emit)
  do
    local half = value + delta / 2
    value = half
  end
  local result = emit(value)
  return result
end

function AddOffset(start, offset, emit)
  local result = start
  result = result + offset
  emit(result)
end

function Sum(total, read)
  local entry = read()
  total = total + (entry or 0)
  return total
end

function Weight(row, amount, active)
  local base = 0
  if active then base = row.weight end
  base = base or 0
  base = base + amount
  return base
end

function Combined(row, amount)
  return amount + (row.weight or 0)
end

function ReadLength(input, count)
  local list = input.items or {}
  count = #list
  return input.label, count
end

function Flag(row, output)
  local active = row:active()
  output = active and "yes" or "no"
  return output
end
