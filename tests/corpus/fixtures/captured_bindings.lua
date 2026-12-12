function Lookup(entries, key, fallback, watch)
  watch(function(t) entries = t end)
  if fallback or entries[key.name] then
    return true
  end
  return false
end

function Compare(value, limit, fallback, watch)
  watch(function(new) value = new end)
  if fallback or value == limit.max then
    return "same"
  end
  return "different"
end

function Choose(entries, key, alternative, watch)
  watch(function(t) entries = t end)
  return key.name and entries[key.name] or alternative
end

function Register(out)
  out.initial = function(x) return x + 1 end
  do
    local function sum(n)
      if n == 0 then return 0 end
      return n + sum(n - 1)
    end
    out.sum = function(n) return sum(n) end
  end
  out.zero = function() return 0 end
  do
    local function factorial(n)
      if n <= 1 then return 1 end
      return n * factorial(n - 1)
    end
    out.factorial = function(n) return factorial(n) end
  end
  return out
end

function Remember(out, key)
  do
    local prefix, count = key, 0
    out.tick = function()
      count = count + 1
      return prefix, count
    end
  end
  local cached = out.value
  local function count(n)
    if n == 0 then return cached end
    return count(n - 1)
  end
  return count
end

function MakeSum(make, flag)
  local result
  if flag then
    local root = make(4, 0)
    local function sum(n)
      if n == 0 then return 0 end
      return n + sum(n - 1)
    end
    result = sum(root)
  end
  return result
end

function Delayed(out)
  do
    local visit
    out.start = function(n)
      return visit(n)
    end
    visit = function(n)
      if n == 0 then return "done" end
      return visit(n - 1)
    end
  end
  return out
end

function Declare(out, build)
  local one = build()
  do
    local f
    out.initial = f
    f = function(n)
      if n == 0 then return one end
      return f(n - 1)
    end
    out.f = f
  end
  return out
end

function Create(load)
  local factory
  do
    local fetch
    fetch = load().fetch
    local info = {name = "example"}
    local methods
    methods = {read = function() return fetch() end}
    factory = function()
      return methods, info
    end
  end
  local fresh, value = factory()
  return fresh, value
end

function CreateWithLoads(load)
  local factory
  do
    local one = load("one")
    local two = load("two")
    local function select(x) return one[x] end
    local value = select(two.key)
    factory = function() return two, value end
  end
  local first, last = factory()
  return first, last
end
