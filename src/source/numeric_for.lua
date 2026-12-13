
-- Lua 5.3 chooses the counter type before converting numeric strings.
local kind, ceil, floor = math.type, math.ceil, math.floor
local minimum, maximum = math.mininteger, math.maxinteger
function H.forprep(initial, limit, step)
  limit = H.assert(H.tonumber(limit), "'for' limit must be a number")
  if kind(initial) == "integer" and kind(step) == "integer" then
    limit = (step < 0 and ceil or floor)(limit)
    -- Saturate the bound. An unreachable bound must still skip a loop
    -- whose initial value equals the nearest representable integer.
    if limit > maximum then
      limit = maximum
      if step < 0 then initial = 0 end
    elseif not (limit >= minimum) then
      limit = minimum
      if step >= 0 then initial = 0 end
    end
  else
    limit = limit * 1.0
    step = H.assert(H.tonumber(step), "'for' step must be a number") * 1.0
    initial = H.assert(H.tonumber(initial), "'for' initial value must be a number") * 1.0
  end
  return initial - step, limit, step
end
