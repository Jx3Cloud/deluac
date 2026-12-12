function Accept(entry, limit, notify)
  if entry == nil or (entry.cost or 0) > limit then
    notify("over")
    return false
  end
  return true
end

function Route(candidate, policy, send)
  if candidate and (candidate.tag or "any") == policy.tag then
    send("tagged")
  else
    send("other")
  end
end

function Dispatch(check, send)
  repeat
    if check("start") then
      local north = check("north")
      local south = check("south")
      if north or not south then
        send("northbound")
        break
      end
    end
    if check("finish") then send("complete") end
  until true
end

function Separate(x, y, send)
  if x then
    if y then send("both") else send("again") end
  else
    send("again")
  end
end
