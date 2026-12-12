function stop_at(rows, save)
  for _, row in ipairs(rows) do
    if row.done then
      local tag = row.tag
      save(function() return tag end)
      break
    end
  end
end

function watch_rows(rows, save)
  local i = 0
  while i < #rows do
    i = i + 1
    local row = rows[i]
    if row.done then
      local last = row.tag
      save(function() return last end)
      break
    end
    local value = row.tag
    save(function() return value end)
    if row.skip then
      i = i + 1
    end
  end
end

function save_total(row, save)
  if row then
    local limit = row.limit
    local lower = row.lower
    local upper = row.upper
    if lower < limit then
      local step = row.step
      save(function() return lower + upper + step end)
      return
    end
  end
  return
end

function delayed_totals(rows, save)
  for _, row in ipairs(rows) do
    local state = {}
    local first, second, third
    state.name = row.tag
    local function key() return row, state.name end
    first, second, third = row.a, row.b, row.c
    save(key, function() return first end, second, third)
  end
end

function visit_pairs(rows, save, skipped)
  local i = 0
  while i < #rows do
    i = i + 1
    local row = rows[i]
    if row.tag then
      local amount = row.a
      save(function() return row.tag, amount end)
      if row.skip and amount then
        i = i + 1
      end
    else
      skipped(row)
    end
  end
end
