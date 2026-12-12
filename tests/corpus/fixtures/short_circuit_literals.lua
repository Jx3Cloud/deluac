function decorate(row)
  local original = row.value
  original = type(original) ~= "function" and function() return original end or original
  return function() return original end
end

function rename(row)
  local name = row.name
  name = name == "red" and "blue" or name == "green" and "white" or name
  return name
end

function count_label(s)
  local n = s.record.count + 1
  local _label = n == 1 and "" or ("#" .. n)
  s.record.count = n
  return n
end

function table_or_nil(x)
  return { { x(), "abc" } } or nil
end

function skip(t)
  if true or not t.value then return end
  t:act()
end

function assign(row)
  row.cb = function() end or nil
end

function collect_names(options)
  return type(options) == "string" and { options } or options or {}
end
