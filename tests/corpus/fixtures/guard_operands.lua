function rewrite(row)
  local a, b = row:read()
  if a and b then
    a = a == "x" and "changed" or a
    row.first = a
    row.last = b
  end
end

function choose(row, items)
  local name = row.name
  if items == nil then
    local ok, value = pcall(row.resolve, name)
    items = ok and value ~= nil and { value } or { name }
  end
  return items
end

function make_reader(reader)
  local key
  return function()
    local value
    while true do
      key, value = reader(key)
      if type(key) ~= "number" or math.floor(key) ~= key then break end
    end
    return key, value
  end
end

function advance(it, key)
  local value = it:first()
  while value and it:more(value) and not it:seen(value, { key = key }) do
    value = it:next()
    if not it:more(value) then return end
  end
  return value
end

function show(t, emit)
  do
    local value = t.item
    if t.ready then emit(value) end
    emit(value)
  end
  if t.ready then emit(t) end
end

function publish(t, emit, fallback)
  do
    local saved = t.item
    t.out = t.ready or fallback
    emit(saved)
  end
  t.out = t.ready or fallback
end

function update(t, p)
  t.node.x, p = t.ready and false or t:read(p), t.more
  return p
end

function relay(t, ...)
  return t.head, t.ready and false or t:read(...), ...
end

function forward(t, emit, ...)
  return emit(t.head, t.ready and false or t:read(...), ...)
end

function store_lazily(receiver, key, read, test, fallback)
  receiver()[key()] = read() or test() and false or fallback()
end

function choose_literal(first, second, fallback)
  return first() and true or second() and true or fallback()
end

function build_result(head, test, read, ...)
  return head, (test() and read()) and false or { read(), ... }
end
