function Label(item)
  local kind, text, enabled
  if item then
    kind = item.kind
    enabled = item.enabled
  end
  if enabled then text = kind end
  return kind, text, enabled
end

function ReadLine(read, mode)
  local opened, problem
  local reading = mode == "r"
  if reading then opened, problem = read(mode) end
  return reading, opened, problem
end

function OpenLog(start, append, binary)
  local stream, mode
  mode = append and "a" or "w"
  mode = binary and mode .. "b" or mode
  stream = start(mode)
  return stream, mode
end

function Extract(path)
  local part = path:match("^([a-z]+):") or path:match("/([a-z]+)$")
  return (part or path):upper()
end

function Walk(read, level)
  local info = read(level)
  local tag = (info or {}).tag
  local first = tag
  while first and tag == first do
    level = level + 1
    info = read(level)
    tag = (info or {}).tag
  end
  return level
end

function Advance(options, index)
  local stop, step = options.stop, options.step
  index = index + step
  if index > stop then return nil end
  return index, index
end

function PickOne(box, out)
  local count = box.items and #box.items or 0
  if count == 1 then
    local item = box.items[1]
    out.kind = item.kind
    return item
  end
  return count
end

function SetRecord(data, read)
  local target = data[1].info
  target.id = read()
  local details = data[1].details
  details.name = "ok"
  details.code = 2
  return data
end

function Delay(clock, fallback, log, window)
  local delay
  local now = clock() or fallback()
  delay = now - window.offset
  log(delay)
  return delay
end

function MakeArgs(t, selectArgs, args)
  local specific = selectArgs(t)
  args = specific and t.list or args
  local result = { t.label }
  return result, args
end

function Compare(a, b, check, normalize)
  local changed = false
  if a ~= b then
    local left = normalize(a)
    local right = normalize(b)
    if right == "group" then
      if left ~= "group" then
        changed = true
      else
        local same = check(a, b)
        if not same then changed = true end
      end
    else
      changed = true
    end
  end
  return changed
end
