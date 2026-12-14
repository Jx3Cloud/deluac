
-- Delegate integer overflow, conversion and the zero-step check to the
-- target VM. The control variable can share the original step slot.
local wrap, yield = coroutine.wrap, coroutine.yield
function H.numbers(initial, limit, step)
  return wrap(function()
    for i = initial, limit, step do yield(i) end
  end)
end

-- Each pending lexical close owns one invocation. Unwind to the level
-- supplied by CLOSE, or all the way out on a return or thrown error.
function H.execute(prototype, s, pc, level)
  while true do
    local tail, values, tailcall, open, close
    pc, tail, values, tailcall, open, close = prototype[pc](s)
    if open then
      local value <close> = s.r[open]
      pc, tail, values, tailcall, close = H.execute(prototype, s, pc, open)
    elseif not pc then
      H.close(s, 0)
    end
    if not pc or (close and close <= level) then
      return pc, tail, values, tailcall, close
    end
  end
end
