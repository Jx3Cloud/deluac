function SelectAction(active, good, name, record)
  if active then
    local label = name:upper()
    if good then
      record(function() return label end)
    else
      record(label)
    end
  else
    record(false)
  end
end

function SelectCallback(which, value)
  local callback
  if which then
    local input = value + 1
    if which == "twice" then
      callback = function() return input * 2 end
    elseif which == "square" then
      callback = function() return input * input end
    else
      callback = function() return input end
    end
  else
    callback = function() return value end
  end
  return callback
end

function ReadTask(make)
  local owner, id, kind, stage
  do
    local t = make()
    owner, id, kind = t.owner, t.id, t.kind
    stage = t.stage
  end
  local function show()
    return owner, id, kind, stage
  end
  local function run()
    return show()
  end
  return run
end

function ResetPair(pair)
  local x, y = pair.x, pair.y
  pair.x, pair.y = nil, nil
  local function check(index)
    if index > 1 then return check(index - 1) end
    return x, y
  end
  return check(3)
end

function Policy(config)
  return function(status)
    local open = config.mode == "on"
    open = open or (config.mode == "on-error" and status ~= 0)
    if open then return 42 end
    return 0
  end
end

function Route(settings)
  return function(count)
    if settings.queue.mode == "auto" or settings.queue.mode == "full" and count > 2 then
      if settings.queue.slow then
        return function() return 100 end
      else
        return function() return 10 end
      end
    else
      local items = {}
      return function() return #items end
    end
  end
end

function UpdatePair(fields, fetch)
  return function(clear)
    if clear then
      fields.first, fields.second, fields.stamp = nil, nil, nil
    else
      fields.first, fields.second, fields.stamp = fetch()
    end
  end
end

function CheckAccess(actor, role, flag)
  return function(ready, kind)
    return kind == "user" and ready() and actor.role == role
      and flag() and (not role or role.name == "staff" and role.active == true)
      and (not actor or actor.visible == true)
  end
end

function CopyType(defaults)
  return function(out, input, size)
    local kind = input.kind
    out.kind = kind
    out.size = size or defaults.size
    return out, nil
  end
end
