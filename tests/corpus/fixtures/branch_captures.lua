function make_writer(enabled, send)
  return function(row)
    return send({
      flag = enabled,
      field = enabled and nil or (row.main or row.name),
      enabled = enabled,
    })
  end
end

function dispatch(show, pair, fast)
  return function(item, suffix)
    if fast then
      return show({item.key, item.text, suffix})
    else
      local key, value = pair(item)
      return show({key, function() return value end, suffix})
    end
  end
end

function parse(api)
  return function(direct)
    if api.status ~= "ready" then
      api.refresh()
      return 0
    else
      if direct then
        local start, stop = api.range(api.source)
        return stop - start
      end
      local failed = false
      local answer = api.apply(function() failed = true end)
      return failed, answer
    end
  end
end

function configure(opts, key, fallback)
  if key then
    do
      local clone = {}
      for k, v in pairs(opts) do
        clone[k] = v
      end
      opts = clone
    end
    opts.name = opts.name or fallback
  end
  local enabled = key == "active"
  return function() return enabled, opts end
end

function build_reader()
  local read = false
  do
    local upper, lower
    do
      local data = string
      upper, lower = data.upper, data.lower
    end
    local join
    function join(key)
      return key .. "!"
    end
    local combined = join(upper("a")) .. lower("B")
    function read()
      return combined
    end
  end
  return read
end
