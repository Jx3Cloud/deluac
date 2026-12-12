function scan(next_key, config, ignore)
  local key
  repeat
    key = next_key()
  until key == nil or not (config.skip or ignore)[key]
  return key
end

function check(value, lookup)
  local kind = type(value)
  local result
  if kind == "number" or kind == "string" or
     kind == "table" and (lookup(value) or {}).ok then
    result = tostring(value)
  end
  if not result then return false end
  return result:sub(1, 1) ~= "z"
end

function read(source)
  local name, a, b, c
  while true do
    do
      local key = source:peek()
      name = key
      if key then source:visit(key) end
    end
    if name == nil then
      a, b, c = nil, source.error.message, nil
      break
    end
    a, b, c = source:fetch()
    if a then break end
  end
  return a, b, c
end
