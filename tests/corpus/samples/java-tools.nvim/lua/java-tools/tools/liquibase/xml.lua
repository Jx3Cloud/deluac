---@mod java-tools.tools.liquibase.xml a small XML reader
---
---@brief [[
---Reads XML into a tree of elements with their 0-based row. Namespace prefixes are
---dropped from tag and attribute names, comments and processing instructions are
---skipped, and CDATA becomes text. It is tolerant: a broken document gives the
---elements read so far.
---@brief ]]

local M = {}

---@class java-tools.xml.Element
---@field tag string
---@field attrs table<string, string>
---@field children java-tools.xml.Element[]
---@field text string
---@field row integer
---@field col integer
---@field s integer 1-based offset of `<`.

local ENTITIES = { lt = '<', gt = '>', amp = '&', quot = '"', apos = "'" }

---@param s string
---@return string
function M.unescape(s)
  return (
    s:gsub('&(#?x?%w+);', function(e)
      if ENTITIES[e] then
        return ENTITIES[e]
      end

      local hex = e:match('^#x(%x+)$')
      local dec = e:match('^#(%d+)$')
      local n = hex and tonumber(hex, 16) or dec and tonumber(dec)

      return n and n < 128 and string.char(n) or ('&' .. e .. ';')
    end)
  )
end

---@param s string
---@return string
function M.escape(s)
  return (s:gsub('&', '&amp;'):gsub('<', '&lt;'):gsub('>', '&gt;'):gsub('"', '&quot;'))
end

local function local_name(n)
  return n:match(':(.+)$') or n
end

---Parses XML text. Returns a synthetic root whose children are the top-level elements.
---@param text string
---@return java-tools.xml.Element
function M.parse(text)
  local starts = { 1 }

  for p in text:gmatch('()\n') do
    starts[#starts + 1] = p + 1
  end

  local function rowcol(off)
    local lo, hi = 1, #starts

    while lo < hi do
      local mid = math.floor((lo + hi + 1) / 2)

      if starts[mid] <= off then
        lo = mid
      else
        hi = mid - 1
      end
    end

    return lo - 1, off - starts[lo]
  end

  local root = { tag = '#root', attrs = {}, children = {}, text = '', row = 0, col = 0, s = 1 }
  local stack = { root }
  local i = 1
  local n = #text

  while i <= n do
    local lt = text:find('<', i, true)
    local top = stack[#stack]

    if not lt then
      top.text = top.text .. M.unescape(text:sub(i))
      break
    end

    if lt > i then
      top.text = top.text .. M.unescape(text:sub(i, lt - 1))
    end

    if text:sub(lt, lt + 3) == '<!--' then
      local e = text:find('-->', lt + 4, true)
      i = e and e + 3 or n + 1
    elseif text:sub(lt, lt + 8) == '<![CDATA[' then
      local e = text:find(']]>', lt + 9, true)
      top.text = top.text .. text:sub(lt + 9, (e or n + 1) - 1)
      i = e and e + 3 or n + 1
    elseif text:sub(lt, lt + 1) == '<?' then
      local e = text:find('?>', lt + 2, true)
      i = e and e + 2 or n + 1
    elseif text:sub(lt, lt + 1) == '<!' then
      local e = text:find('>', lt + 2, true)
      i = e and e + 1 or n + 1
    elseif text:sub(lt, lt + 1) == '</' then
      local e = text:find('>', lt + 2, true)
      local name = local_name(vim.trim(text:sub(lt + 2, (e or n + 1) - 1)))

      -- Pop up to the matching element, so a missing close tag does not derail the rest.
      for k = #stack, 2, -1 do
        if stack[k].tag == name then
          for _ = #stack, k, -1 do
            stack[#stack] = nil
          end

          break
        end
      end

      i = e and e + 1 or n + 1
    else
      -- Find the end of the tag, skipping `>` inside quoted attribute values.
      local j = lt + 1
      local quote

      while j <= n do
        local c = text:sub(j, j)

        if quote then
          if c == quote then
            quote = nil
          end
        elseif c == '"' or c == "'" then
          quote = c
        elseif c == '>' then
          break
        end

        j = j + 1
      end

      local inner = text:sub(lt + 1, j - 1)
      local self_closing = inner:sub(-1) == '/'

      if self_closing then
        inner = inner:sub(1, -2)
      end

      local name = inner:match('^([%w_:%.%-]+)')

      if name then
        local attrs = {}

        for k, _, v in inner:gmatch('([%w_:%.%-]+)%s*=%s*(["\'])(.-)%2') do
          attrs[local_name(k)] = M.unescape(v)
        end

        local row, col = rowcol(lt)
        local el = { tag = local_name(name), attrs = attrs, children = {}, text = '', row = row, col = col, s = lt }
        table.insert(top.children, el)

        if not self_closing then
          stack[#stack + 1] = el
        end
      end

      i = j + 1
    end
  end

  return root
end

---Children of `el` with a tag.
---@param el java-tools.xml.Element
---@param tag string
---@return java-tools.xml.Element[]
function M.children(el, tag)
  local out = {}

  for _, c in ipairs(el.children) do
    if c.tag == tag then
      out[#out + 1] = c
    end
  end

  return out
end

---The first descendant with a tag, depth first.
---@param el java-tools.xml.Element
---@param tag string
---@return java-tools.xml.Element|nil
function M.find(el, tag)
  for _, c in ipairs(el.children) do
    if c.tag == tag then
      return c
    end

    local d = M.find(c, tag)

    if d then
      return d
    end
  end
end

return M
