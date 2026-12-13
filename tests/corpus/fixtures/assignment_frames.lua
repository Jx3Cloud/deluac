function distribute(dst, src, key, fallback, watch)
  do
    local previous = src.previous
    watch(previous)
  end
  dst[src.index], dst.second, dst.third = src[key] or fallback, src:check(key) and key, src.tail
end

function select_pair(dst, key, src, fallback)
  dst[key], dst.other = src.enabled and false or fallback, src.extra
end

function update_pair(dst, src, key, value)
  dst.first, dst.second, value = src.first or value, src.second or key, src.last or value
  return value
end

function pad_pair(dst, src, watch)
  dst.first, dst.second, dst.third = src.first, src.second
  watch()
  dst.first, dst.second, dst.third = src.first, src.second
end

function move_key(dst, src, key, fallback)
  dst[key], key, dst.last = src.current or fallback, src.next, src.tail
  return key
end

function keep_value(dst, src, value)
  dst.out, value = src.current or value, src.enabled and false or value
  return value
end

function stage_before_identity(dst, src, key, keep)
  dst[key], dst.other, keep = src.current, src.enabled and false or key, keep
  return keep
end

function stage_before_capture(...)
  local dst, src, keep, key = ...
  dst[key], dst.other, keep = src.current, src.enabled and false or nil, keep
  return function() return keep end
end

function stage_saved_key(dst, src, key)
  local function choose()
    key = src.next
    return src.current
  end
  dst[key], dst.other, key = choose(), src.enabled or key, key
  return key
end

function stage_saved_receiver(dst, src)
  dst.out, dst = src.current or src.extra, dst
  return dst
end

function write_local(dst, src, value)
  local held = src.current or value
  dst.out = src.enabled and false or held
  return held
end

function write_captured(dst, src, value)
  local held = src.current or value
  local function get() return held end
  dst.first, dst.second = nil, "ready"
  dst.out = held
  return get
end
