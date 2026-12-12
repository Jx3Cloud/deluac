function Reset(action, schedule)
  if type(action) == "string" then
    local key = action
    action = function() return schedule(key) end
  end
  local other = schedule("extra")
  return function() return action(), other end
end

function Observe(options, install)
  local log = {}
  if options.active then
    local function append(value)
      log[#log + 1] = value
    end
    install("open", append)
    install("close", append)
  end
  local marker = options.name
  return function() return log, marker end
end

function Transfer(input, output, index)
  for _, item in ipairs(input) do
    local copy = item
    output[index] = copy
    index = index + 1
  end
  return index
end

function Parse(stream)
  stream.started = true
  while true do
    local more, err = stream:next()
    if err then return nil, err end
    if not more then break end
  end
  return true
end

function Format(options, text)
  do
    local count = options.count or options.size
    if count then text = text .. tostring(count) end
  end
  if options.final then text = text .. "." end
  return text
end

function Keep(options, watch)
  local current
  watch(function() return current end)
  current = options.active
  if current then
    current = function() return "active" end
  end
  return current
end
