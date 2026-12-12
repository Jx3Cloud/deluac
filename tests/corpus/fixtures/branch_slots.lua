function TryPaths(text)
  local path
  do
    local _, pos = text:find("one")
    if pos then path = text:sub(1, pos) end
  end
  if not path then
    local _, pos = text:find("two")
    if pos then path = text:sub(1, pos) end
  end
  return path
end

function Strip(value)
  do
    local pos = value:find("#", 1, true)
    if pos then value = value:sub(1, pos - 1) end
  end
  if value:find("=", 1, true) == 1 then
    local left, right = value:match("(.+)=(.*)")
    return left, right
  end
  return value
end

function Wait(check, lock, run)
  local needs
  do
    local state = check()
    needs = state ~= "done" and state ~= "ready"
  end
  if needs and lock then
    run("waiting")
    local ok, msg = lock:wait()
    if not ok then return nil, msg end
    return true
  end
  if needs then
    local msg
    lock, msg = run("new")
    if not lock then return nil, msg end
  end
  local first, second = run("task")
  if needs then lock:post() end
  return first, second
end

function ReadUntil(nextItem)
  local a, b, c
  local count = 0
  while true do
    local value = nextItem()
    a = value.a or a
    b = value.b or b
    c = value.c or c
    if a and b and c then break end
    count = count + 1
  end
  return a, b, c, count
end

function Choose(active, data, compute)
  if active then
    for i = 1, #data do data[i] = i end
    return
  elseif data:check() then
    local n = data[1]
    local x, y, z = compute(n)
    return function() return n, x, y, z end
  end
end

function SelectTask(t, check, run)
  local common = t.extra
  if #t > 0 then
    local name = t.name
    return run({name, 1}, function() return name, common end)
  elseif check() then
    local key = t.next()
    local cfg = t.map[key] or {n = 1}
    return run({key, cfg.n or 1}, function() return cfg.n, common end)
  else
    local key = t.other()
    local option = t.select("item", {key = key})
    local a = t.map[key] or {n = 1}
    local b = t.map[option] or {n = 2}
    return run({key, a.n or 1, option, b.n or 2}, function() return a.n, b.n, common end)
  end
end
