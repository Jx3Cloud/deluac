local function create(key)
  return {
    add = function(a) return a + key end,
    twice = function(b) return 2 * b end
  }
end

local compute
do
  local add, twice
  do
    local ops = create(4)
    add, twice = ops.add, ops.twice
  end
  local score = twice(add(3))
  compute = function(n) return score + n end
end

out = { result = compute(5) }

function inspect(row)
  do
    local old = row.source.kind
    if old then
      row.state.current.kind = old
    end
  end
  if not row.state.current.kind then
    row.state.current.kind = "empty"
  end
  do
    local flag = row.source.mark
    if flag then
      row.mark = flag
      return
    end
  end
  if row.source.tag == "x" then
    row.mark = "test"
  end
end

function score(n)
  do
    local first = n + 3
    local second = n * 3
    out.sum = first + second
  end
  if n % 2 == 0 then
    return out.sum
  end
  return n
end

local function unpack_pair(row)
  return row.left, row.right
end

function copy_pair(row)
  do
    local first, second = unpack_pair(row)
    if first then
      row.saved = second
    end
  end
  do
    local item = (row.options or {}).label
    if item then
      row.label = item
    end
  end
  local first, second = unpack_pair(row)
  return first, second
end

function describe(xs)
  local rows
  do
    local result = {}
    local count = 1
    local values = xs.values
    for i = 1, #values do
      result[count] = values[i]
      count = count + 1
    end
    rows = result
  end
  if #rows == 1 then
    return "[" .. tostring(rows[1]) .. "]"
  else
    return "{" .. table.concat(rows, ",") .. "}"
  end
end
