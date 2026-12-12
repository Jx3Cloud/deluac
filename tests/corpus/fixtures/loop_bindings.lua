function FindValue(text, patterns)
  for _, pattern in ipairs(patterns) do
    local start = 1
    local stop, value
    while start do
      start, stop, value = text:find(pattern, start)
      if value then return value end
      if start then start = stop + 1 end
    end
  end
end

function Drain(next_item, last)
  repeat
    local item = next_item()
    if item then last = item end
  until item == nil
  return last
end

local state = { slots = {} }
function Release(index, receive)
  if state.slots[index] then
    state.slots[index] = nil
    local previous = state.active
    receive(function() return previous end)
  end
end
function Replace(index, value)
  state.slots[index] = true
  state.active = value
end

function Commands()
  return arg[1]
end

function Schedule(active, install, value)
  if active then
    local previous
    install(function() return previous end)
    previous = value
  end
end
