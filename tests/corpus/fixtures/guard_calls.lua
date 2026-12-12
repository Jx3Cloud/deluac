function lookup(fetch, skip)
  local label
  if skip then
    label = "skip"
  else
    local key = fetch()
    label = ({a = "first", b = "second"})[key]
  end
  return label
end

function announce(send, item)
  local silent = false
  send(string.format("[%s]%s", silent and "mute" or "", item))
end

function reader(mode, empty, show)
  return function(result)
    if mode == "all" or mode == "some" and not empty(result.rows or {}) then
      show(result)
    end
  end
end

function check_rows(enabled, result, count)
  if enabled == nil then
    return nil
  elseif enabled and (not result or not (count(result.rows or {}) > 0)) then
    return false
  else
    return true
  end
end

function visit_rows(rows, visit)
  if not rows then
    return false
  elseif type(rows) == "table" then
    for key, value in ipairs(rows) do
      local keep = false
      repeat
        local kind = type(value)
        if kind == "string" then
          visit(value)
        elseif kind == "boolean" then
          if not value then
            keep = true
            break
          end
          visit(key)
        else
          break
        end
        keep = true
      until true
      if not keep then
        break
      end
    end
  else
    visit(rows)
  end
end
