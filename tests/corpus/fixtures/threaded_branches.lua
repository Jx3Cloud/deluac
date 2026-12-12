function Drain(read, warn)
  local result, count = {}, 0
  while true do
    local row, problem = read()
    if row then
      count = count + 1
      result[count] = row.value
    elseif problem then
      warn(problem)
      break
    else
      break
    end
  end
  return result
end

function Accumulate(nextItem)
  local x, y, z
  while true do
    local row = nextItem()
    x = row.x or x
    y = row.y or y
    z = row.z or z
    if x and y and z then break end
  end
  return x, y, z
end

function Traverse(queue, apply)
  local index = 1
  while true do
    local item = queue[index]
    if item == 1 or item == 2 then
      index = index + 1
    elseif item then
      if item < 0 then
        if apply(item) then return index end
      else
        apply(item)
        index = index + 1
      end
    else
      if index > #queue then return index end
      index = index + 1
    end
  end
end

function Gather(read, enabled)
  local result = {}
  while true do
    local item = read()
    if not item then return result end
    local value = item.value
    if enabled or item.valid then
      result[#result + 1] = value
    end
  end
end

function Accept(out, read)
  local value, reason = read()
  if not value then
    out.item, out.message = value, "empty " .. reason
  else
    out.item, out.message = value, "data " .. reason
  end
  return out
end

function CheckQueue(read, ready, note)
  while true do
    local item, state = read()
    if item and item ~= "" then note(item) end
    if not item and (state == "done" or ready()) then return end
  end
end
