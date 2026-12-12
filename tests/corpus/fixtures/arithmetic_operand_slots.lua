function resolve(obj, send)
  local value = obj:get()
  send(value or obj:default())
end

function count(bytes)
  local a = bytes.major
  local b = bytes.minor
  local c = bytes.patch
  local v = a
  v = (v + b) * 10
  v = v + c
  return v
end

function store(source, out)
  local offset = source.offset
  local marker = source.marker
  local step = source.step
  out.tag = marker
  offset = offset + step
  out.pos = offset
  return out
end

function accumulate(source)
  local v = source.start
  local shift = source:shift()
  v = v + source:part(shift)
  v = v + source:part(shift)
  return v
end
