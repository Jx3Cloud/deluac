function put(t, k, v)
  local bucket = t.bucket
  if bucket then
    bucket[k] = v
  elseif v ~= nil then
    bucket = {[k] = v}
    t.bucket = bucket
  end
end

function storePair(t, raw)
  local a, b = raw:match("(%d+):(%d+)")
  if a then
    a, b = tonumber(a), tonumber(b)
    t[a] = b
  end
end

function options(row)
  local a, b, c, d
  local kind = type(row)
  if kind == "table" then
    d = assert(row.d)
    a, b, c, d = row.a or 1, row.b or 2, row.c or 3, d
  end
  return a, b, c, d
end

function choose(rows, key)
  local item = rows[1]
  for i, t in ipairs(rows) do
    if t.k == key then
      item = rows[i + 1]
      if not item then
        item = rows[1]
      end
      break
    end
  end
  return item
end

function score(rows, bonus)
  local total = 0
  for _, t in ipairs(rows) do
    local s = t.score
    if s > 0 then
      s = s * (1 + t.rate)
      s = s * (1 + bonus(t))
      total = total + s
    end
  end
  return total
end

function make(x, fn)
  if not fn then
    local y
    y = tonumber(x)
    local z
    z = function() return y end
    fn = z
  end
  return fn
end

function wrap(value)
  local fn
  if value then
    local text = tostring(value)
    local a
    a = function(v) return "[" .. v .. "]" end
    local b
    b = function(v) return a(v) end
    fn = function() return b(text) end
  end
  return fn
end
