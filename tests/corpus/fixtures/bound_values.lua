function display(info)
  local title = info.title
  if not title then
    local line = (info.path or info.name) .. ":" .. info.line
    title = line
  end
  return {title = title}
end

function blocked(options, code, version)
  local disabled = options.rules[code]
  local ok = not (disabled or (code ~= 4 and (code ~= 6 or version ~= 1)))
  if not ok then return code end
  return false
end

function counter(limit, nextStep)
  local total = 0
  return function()
    local n = 0
    repeat
      n = n + 1
      local amount = nextStep()
      total = total + amount
    until n == limit
    return total
  end
end

function receiver(events)
  return function(queue)
    while true do
      local kind, value = queue:read()
      if not kind then return nil, value end
      local tag = kind
      if events.stop == tag then
        queue.active = false
        return queue:finish(value)
      end
    end
  end
end

function label(value)
  local text
  if type(value) == "number" then
    text = tostring(value)
  else
    local name = tostring(value)
    text = "[" .. name .. "]"
  end
  local function repeatLabel(n)
    if n == 1 then return text end
    return text .. repeatLabel(n - 1)
  end
  return repeatLabel
end

function update(make, enabled)
  local row = make()
  if enabled then
    local id = tostring(row.id)
    row.tag = id
    local item = make(id):with({size = 3})
    row.selected = item
  end
  return row
end

function factory(load)
  local fn
  do
    local ok, value = pcall(load)
    if ok then fn = value else fn = function() return 0 end end
  end
  local first
  first = function(n) return n + 1 end
  local second
  second = function(n) return first(n) + 1 end
  return fn, second
end
