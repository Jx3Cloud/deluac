function choose_field(row, take)
  local selected
  if take then
    local item = row.value
    selected = item
  end
  return selected
end

function pack_stats(row)
  local out = {}
  if row then
    local data = {
      total = row.amount and row.amount.total,
      units = row.amount and row.amount.units
    }
    out.metrics = data
  end
  return out
end

function copy_defaults(row, out)
  out.first, out.second = row.first or 1, row.second or 2
end

function copy_flags(row)
  row.has_name, row.visible = #row.name > 0, row.tag ~= "hide"
end

function build_handlers(keys, value)
  local handlers = {
    [keys.open] = function() return value end,
    [keys.close] = function() return value + 1 end
  }
  local previous = handlers[keys.open]
  return handlers, function() return previous end
end

function make_record(row)
  local record = {
    label = row.label,
    count = row.hidden and nil or row.count,
    owner = row.owner
  }
  return record
end
