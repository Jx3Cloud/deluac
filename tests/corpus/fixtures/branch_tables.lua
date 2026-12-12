function make_tools()
  local tools = {
    inc = function(x) return x + 1 end,
    dec = function(x) return x - 1 end,
  }
  if true then
    -- Keep the unreachable arm behind an unconditional jump.
  else
    local spare = {first = math.abs, last = math.floor}
  end
  return tools
end

function setup(api, emit)
  return function()
    local mode = api.mode
    do
      local wait = 1
      if mode == "pause" then wait = api.wait / 10 end
      if mode == "run" then
        api.job = {delay = wait}
      elseif api.state == "ready" then
        api.backup = {delay = wait}
      end
    end
    if mode ~= "run" or api.force then
      local delay = api.wait or 5
      local first = {time = 1}
      local function read() return first.time end
      local ok, err = emit(delay, read)
      if err then api.report(err) end
      local second = {time = 2}
      local function again() return second.time end
      local ok2, err2 = emit(delay, again)
      if err2 then api.report(err2) end
      if api.more then
        local third = {time = 3}
        local function last() return third.time end
        emit(delay, last)
      end
    end
  end
end
