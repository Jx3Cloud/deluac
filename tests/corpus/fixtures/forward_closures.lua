function Select(value, take)
  if not take then return false end
  local alias = value
  return alias
end

function Readers(seed)
  local offset = seed * 2
  local read
  do
    local left
    left = function(n) return n + offset end
    local right
    right = function(n) return n - offset end
    read = function(n) return left(n), right(n) end
  end
  local other = seed + 10
  return read, other
end

function Open(seed)
  local offset = seed * 2
  local value, read
  read = function() return value, offset end
  value = seed
  return read
end

function Recursive()
  local read
  do
    local sum
    sum = function(n)
      if n == 0 then return 0 end
      return n + sum(n - 1)
    end
    read = function(n) return sum(n) end
  end
  local other = 5
  return read, other
end
