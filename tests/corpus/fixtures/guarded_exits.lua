function Drain(read)
  while true do
    local data, message = read()
    if not data then return nil, message end
    if data == "" then return true end
  end
end

function Scan(text, pos)
  while true do
    local current, following = text:byte(pos, pos + 1)
    if current == 64 and following == 64 then
      pos = pos + 2
    elseif current == 32 then
      pos = pos + 1
    elseif current then
      return pos, current
    else
      return nil
    end
  end
end

function Retry(check, read)
  while true do
    repeat
      local value = read()
      if value == nil then break end
    until check(value)
    if check(false) then return true end
  end
end

function Factory(test, name)
  local tag = name or "default"
  local apply
  if test then
    apply = function(x) return x end
  else
    apply = function() return tag end
  end
  return apply
end

function Choose(test, name)
  return test and function(x) return x end or function() return name end
end

function Converted(enabled, text)
  return not not (enabled and text:find("x"))
end

function Separate(enabled, text)
  return text == "" or (not not enabled and not not text:find("x"))
end

function Fetch()
  local result
  do
    local key = Settings().key
    if key then
      result = Read(key)
    else
      result = Read()
    end
  end
  if result then
    return Finish(result)
  else
    return {}
  end
end

function Updated(setup, lookup, consume)
  local result = false
  if setup then
    local value
    do
      local key = setup().key
      if key then
        value = lookup(key)
      else
        value = lookup()
      end
    end
    if value then result = consume(value) end
  end
  return result or {}
end
