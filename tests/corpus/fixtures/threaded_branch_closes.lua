function collect(nextLine)
  local count = 0
  local line
  while true do
    line = nextLine()
    if not line or line:find("^%s*$") then break end
    count = count + 1
  end
  return count
end

function merge(out, defaults)
  for k, v in pairs(defaults) do
    if out[k] == nil then
      assert(type(k) == "string", "expected a name")
      out[k] = v
    elseif k == "run" then
      local first = out[k]
      out[k] = function() return v + first() end
    end
  end
end

function wrapResult(tag, make)
  if tag then
    local x, y, z = make(tag)
    if x == "left" then
      return function() return x end
    elseif y == "a" or y == "b" then
      local temp
      y, temp = make(z)
      return function() return x, y, temp end
    else
      return nil, "bad input"
    end
  end
end

function choose(flag, prepare, apply)
  local result
  if flag then
    local ok, item = prepare()
    if ok and item then
      local key = item.name
      local a, b
      apply(function()
        a, b = item[key], item.next
      end)
      if a and b then
        result = a + b
      end
    end
  else
    result = false
  end
  return result
end

function dispatch(items, first, get)
  for i, item in ipairs(items) do
    local active = get(item)
    if active then
      local n = first(items, i)
      if active.done then
        return n
      elseif active.read then
        local read = active.read
        return function() return read(n) end
      end
    end
  end
end

function visit(rows, save)
  local changed
  for _, row in ipairs(rows) do
    local key = row.k
    if key == "a" then
      changed = false
    elseif key == "b" then
      changed = nil
      local n = row.value
      save(function() return key, n end)
    elseif key == "c" then
      changed = true
    end
  end
  return changed
end

function bind(rows, save)
  for _, row in ipairs(rows) do
    local label = row.name
    if label and row.active then
      save(function() return label, row.value end)
    end
  end
end
