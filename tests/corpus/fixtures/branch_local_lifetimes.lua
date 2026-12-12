function choose_result(query, key, status)
  do
    local value, err, stale, stamp = query(key)
    if err then
      return nil, err
    end
    if value ~= nil and not stale then
      return value, stamp
    end
  end
  if status == "offline" then
    local reason = "no data"
    if key then
      return nil, reason
    end
    return false
  end
  local value, err, stale, stamp = query(false)
  return value, err, stale, stamp
end

function collect_names(items, inspect)
  local names
  do
    local list = {}
    local offset = 1
    for i = 1, #items do
      list[offset] = items[i].name
      offset = offset + 1
    end
    names = list
  end
  if inspect() then
    inspect(names)
  end
  return names
end

function format_port(domain, port, secure)
  local address
  do
    local explicit
    if secure then
      explicit = port ~= 443
    else
      explicit = port ~= 80
    end
    if explicit then
      address = string.format("%s:%d", domain, port)
    else
      address = domain
    end
  end
  return domain, port, address
end

function find_modules(fetch)
  local reader
  do
    local found
    found, reader = fetch("reader")
    if not found then
      reader = {}
    end
  end
  local writer
  do
    local found
    found, writer = fetch("writer")
    if not found then
      writer = fetch("fallback")
    end
  end
  local mode = string.len
  return reader, writer, mode
end

function get_duration(clock, rows, enabled, report)
  local result
  do
    local data = {}
    local index = 1
    for value in rows() do
      data[index] = value
      index = index + 1
    end
    result = data
  end
  if enabled then
    local elapsed = clock() - enabled
    report(elapsed)
  end
  return result
end

function handle_task(load, fallback)
  local handler
  do
    local found, task = load()
    if found then
      handler = task
    else
      handler = function() return fallback end
    end
  end
  local function run() return handler() end
  local left, right
  left = run()
  right = run()
  return left, right
end

function checked_label(read, source, log)
  local entry, message = read()
  if message then
    return nil, message
  end
  if not entry.name then
    message = "missing"
    log(message)
    return nil, message
  end
  return source[entry.name]
end

function notify_once(exchange, key, notify)
  do
    local name = "task:" .. key
    local ok, msg = exchange(name)
    if not ok then
      return nil, msg
    end
    if msg then
      ok, msg = exchange(msg)
      if not ok then
        return nil, msg
      end
    end
    local saved, err = exchange("commit")
    if not saved then
      return nil, err
    end
  end
  notify(key)
  return true
end
