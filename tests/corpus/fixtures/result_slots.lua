function ReadInto(records, ids, read)
  local failure
  for _, id in ipairs(ids) do
    records[id], failure = read(id)
    if failure then
      failure = "item " .. id .. ": " .. failure
      break
    end
  end
  return failure
end

function PushResults(out, get)
  local current, err
  current, err = get(function() return 9 end)
  out.current = current
  return err
end

function Parse(text)
  local _, left, right
  _, _, left, right = text:find("(%d+):(%d+)")
  if right then
    local inner
    _, _, inner, right = right:find("(%d)(%d+)")
    if right then left = inner end
  end
  return left, right
end

function Register()
  local name, suffix = "first", "last"
  local mod = { ops = {} }
  mod.ops.list = {}
  function mod.ops.list.read() return name end
  function mod.ops.list.next() return name .. suffix end
  function mod.ops.list.tail() return suffix end
  local function run() return name end
  function mod.ops.list.get() return run() end
  return mod
end

function Connect(client, address)
  local ok, msg
  do
    local socket = address.socket
    if socket then
      ok, msg = client:connect(socket, address.opts)
    else
      ok, msg = client:connect(address.host, address.port, address.opts)
    end
  end
  if not ok then return nil, msg end
  return ok
end

function WrapDetails(record, fetch)
  return function(name)
    record.first, record.last = fetch(name)
    local value = record.first
    if type(value) == "number" then
      record.value = value * 2
    else
      record.value = value
    end
    return record.value
  end
end

function ReplaceKey(tbl, key, produce)
  local value, new_key = produce()
  key = new_key
  tbl[key] = value
  return key
end

function KeepResults(out, producer, audit)
  local first, second = producer()
  out.second = second
  out.first = first
  audit(out)
end
