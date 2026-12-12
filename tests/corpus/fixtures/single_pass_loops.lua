function count_scores(scores)
  local sum = 0
  for i = 1, #scores do
    local proceed = false
    repeat
      local score = scores[i]
      if score < 0 then
        proceed = true
        break
      elseif score == 0 then
        break
      end
      sum = sum + score
      proceed = true
    until true
    if not proceed then
      break
    end
  end
  return sum
end

function capture_rows(rows)
  local out = {}
  for i = 1, #rows do
    repeat
      if rows[i] == false then
        break
      end
      local row = { data = rows[i] }
      out[i] = function()
        return row.data
      end
    until true
  end
  return out
end

function collect_ready(items, advance)
  for _, item in ipairs(items) do
    while true do
      local ready = advance(item)
      if ready then
        break
      end
    end
  end
end

function wait_or_reset(queue, wait)
  if wait then
    while true do
      local value = queue.pop()
      if value == 0 then
        break
      end
    end
  else
    queue.reset()
  end
  return queue.count()
end

function make_labels(records)
  local labels = {}
  for i = 1, #records do
    repeat
      local record = records[i]
      if not record then
        break
      end
      local key = record.key
      local name
      if record.enabled then
        name = key or "active"
      else
        name = key or "inactive"
      end
      local first = string.upper(name)
      local last = record.suffix
      labels[i] = function()
        return first, last
      end
    until true
  end
  return labels
end

function make_labels_by_key(records)
  local labels = {}
  for i, record in pairs(records) do
    local tag = nil
    local context = {}
    repeat
      if type(record) ~= "table" then
        break
      end
      if record.ignore then
        break
      end
      local item = record.key
      local key = item or record.title
      local name
      if record.enabled then
        name = key or "active"
      else
        name = key or "inactive"
      end
      tag = record.kind
      local first = string.upper(name)
      local last = record.suffix
      labels[i] = function()
        return first, last, tag, context, record
      end
    until true
  end
  return labels
end
