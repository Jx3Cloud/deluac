function label(kind, row, fetch)
  local text = kind == "main"
    and (fetch({active = true}).id == row and "here" or "away")
    or (kind == "aux" or kind == "tmp") and "secondary" or "normal"
  return text
end

function listify(value, empty, list)
  value = value or {}
  value = empty(value) and {} or list(value) and value or {value}
  return value
end

function include(row, prior, following, check)
  local index = row.index
  local first = row.active == true
    and (index == 1 or (prior and check(prior) == index))
    and not (following and following.index == index + 1)
  return first
end

function formatter(enabled, text)
  return function(prefix, suffix, left, right)
    local wrap = enabled and (left or right)
    return prefix .. (wrap and ("(" .. text .. ")") or text) .. suffix
  end
end

function choose(flag, mode, name, fallback)
  if flag then
    if mode == 1 then
      name = name or fallback()
    end
  else
    return "skip"
  end
  return name
end

function choose_direct(flag, mode, name, fallback)
  if flag then
    if mode == 1 then
      if not name then name = fallback() end
    end
  else
    return "skip"
  end
  return name
end
