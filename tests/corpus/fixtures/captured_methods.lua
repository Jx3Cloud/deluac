function Gather(source, count)
  local out = {}
  for i = 1, count do
    local value = source:read(i + 1)
    out[i] = function() return value end
  end
  return out
end

function Save(source, dest)
  do
    local item = source:read(source:limit() - 1)
    dest.first = function() return item end
  end
  do
    local item = source:read(2)
    dest.second = function() return item end
  end
end

function Register(source, accept, save)
  if accept then
    local value = source:read(3)
    save(function() return value end)
  end
  return source:limit()
end
