function drain(state, emit)
  do
    local first = state.first
    emit(first)
  end
  do
    local second = state.second
    emit(second)
  end
  while state.active and state:ready() do
    local item = state.current
    emit(item)
  end
end

function poll(state, step)
  local limit = state.limit
  while true do
    if state.active and state:finished(limit) then break end
    step(state)
  end
  return limit
end

function checkpoints(state, save, advance)
  repeat
    repeat
      local item = advance()
      save(function() return item end)
    until item > 1 and state:finished(item)
  until state.done
end

function collect(count, state, save)
  local previous = state.initial
  for i = 1, count do
    do
      local label = state.label
      save(label)
    end
    repeat
      local item = state:next()
      save(function() return previous, item end)
    until item and state:finished(item)
  end
  previous = state.final
end

function update(row, key, count)
  do
    local saved = row
    row.read = function() return saved end
  end
  while true do
    if row.stopped or count == 0 then break end
    row.first, row.last = row[key] or count, count
    count = count - 1
  end
end

function clear(row, emit, key)
  do
    local a, b = row.a, row.b
    row[row.name] = row[key] and false or nil
    emit(b, a)
  end
  row[row.name] = row[key] and false or nil
  emit(row[row.name])
end
