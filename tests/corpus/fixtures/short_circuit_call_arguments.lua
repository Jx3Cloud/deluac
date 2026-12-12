function notify(callback, err, response)
  (callback or function() end)(err and nil or response.value, err)
end

function visit(list, done)
  for _, cb in ipairs(list) do
    cb(done, done and nil or "pending")
  end
end

function run(stream, sink)
  local ok = true
  while true do
    local part = stream:read()
    if not part then break end
    ok = ok and sink:put(part)
  end
  return ok and stream:close()
end

function map(list, validate)
  local ok = true
  if ok then
    for k, value in pairs(list) do
      list[k] = type(value) == "number" and function() return value end or value
      ok = ok and validate(list[k])
    end
  end
  return ok
end

function clear(obj, flag)
  local calc = obj.calc
  Shared.a, Shared.b, Shared.c = obj.x - 1, flag, calc(obj)
  obj:finish()
  Shared.a, Shared.b, Shared.c = nil, nil, 0
  obj.label = flag and "x" or "y"
  return obj
end

function track(config)
  local first, last, chosen, previous
  return function(item, enabled)
    if enabled then
      first, last = first or item, item
      chosen = chosen or (previous and item.name ~= config and item or nil)
      previous = not previous and item or previous
    end
    return first, last, chosen
  end
end

function run_if(stream, sink)
  local ok = true
  while true do
    local part = stream:read()
    if not part then break end
    if ok then ok = sink:put(part) end
  end
  return ok and stream:close()
end

function map_if(list, validate)
  local ok = true
  if ok then
    for k, value in pairs(list) do
      list[k] = type(value) == "number" and function() return value end or value
      if ok then ok = validate(list[k]) end
    end
  end
  return ok
end
