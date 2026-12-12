function start(root, target)
  local x, y = target:read()
  if not root.data then
    if target:valid() then
      local a, b
      root.data, a, b = target:build(x, y)
      root.a = a
      root.b = b
    else
      return nil, "invalid"
    end
  end
  local err
  local notes = {}
  local function add(text) notes[#notes+1] = text end
  add(root.a)
  return notes, err
end

function adjust(x, y, options)
  if x and y then
    local m, n = options:read()
    do
      local a = options:left()
      local b = options:right()
      if options.swap then a, b = b, a end
      m = a or m
      n = b or n
    end
    local a, b, c = options:values()
    x = (a + b + c > 0) and m or n
  end
  return x
end
