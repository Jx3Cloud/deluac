function Extra(out, input)
  local key, saved = input.key, input.saved
  out[key], out.last = nil, input.first, nil, nil
  return out, key, saved
end

function Padded(out, input)
  local key, saved = input.key, input.saved
  out[key], out.last, saved = input.first, input.preferred or input.fallback
  return out, key, saved
end

function Tail(out, input, ...)
  local key, saved = input.key, input.saved
  out[key], saved = input.first, ...
  return out, key, saved
end

function Copies(out, input)
  local key, slot, saved = input.key, 4, input.saved
  out[key], slot, saved = key, slot, saved
  slot = input.replacement
  return out, slot, key
end
