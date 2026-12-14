---@mod java-tools.java.literals Java string literals as one text
---
---@brief [[
---A query or expression is often several string literals joined with `+`, or a text
---block. These helpers treat them as one text and map every offset in it back to the
---buffer, so the languages inside strings (JPQL, SQL, SpEL) report exact positions.
---
---Offsets are 1-based. Text is raw source, so `\"` stays two bytes.
---@brief ]]

local M = {}

---The joined content of string tokens.
---@param strings java-tools.java.Token[]
---@return string
function M.text(strings)
  local parts = {}

  for i, s in ipairs(strings) do
    parts[i] = s.v
  end

  return table.concat(parts)
end

---Buffer offset of an offset in the joined text. Past the end lands after the last string.
---@param strings java-tools.java.Token[]
---@param offset integer
---@return integer
function M.to_buffer(strings, offset)
  local acc = 0

  for _, s in ipairs(strings) do
    if offset <= acc + #s.v + 1 then
      return s.vs + (offset - acc) - 1
    end

    acc = acc + #s.v
  end

  local last = strings[#strings]
  return last.vs + #last.v
end

---Offset in the joined text of a buffer offset, or nil when it is outside the strings.
---@param strings java-tools.java.Token[]
---@param pos integer
---@return integer|nil
function M.offset(strings, pos)
  local acc = 0

  for _, s in ipairs(strings) do
    if pos >= s.vs and pos <= s.vs + #s.v then
      return acc + (pos - s.vs) + 1
    end

    acc = acc + #s.v
  end
end

---Every annotation of a scanned file with what it is on: the type, a field or a
---method, with the method's parameters at hand for expressions that name them.
---Annotations nested in others, like @CacheEvict inside @Caching, come along too.
---@param file java-tools.java.File
---@return {
---  ann: java-tools.java.Annotation,
---  type: java-tools.java.Type,
---  method?: java-tools.java.Method,
---  field?: java-tools.java.Field,
---  parent?: java-tools.java.Annotation
---}[]
function M.annotations(file)
  local out = {}

  local function add(ann, owner)
    out[#out + 1] = vim.tbl_extend('keep', { ann = ann }, owner)

    for _, v in pairs(ann.args) do
      local values = v.kind == 'array' and v.value or { v }

      for _, item in ipairs(values) do
        if item.kind == 'annotation' then
          add(item.value, vim.tbl_extend('force', owner, { parent = ann }))
        end
      end
    end
  end

  for _, t in ipairs(file.all_types) do
    for _, a in ipairs(t.annotations) do
      add(a, { type = t })
    end

    for _, f in ipairs(t.fields) do
      for _, a in ipairs(f.annotations) do
        add(a, { type = t, field = f })
      end
    end

    for _, m in ipairs(t.methods) do
      for _, a in ipairs(m.annotations) do
        add(a, { type = t, method = m })
      end

      -- Parameter annotations, like @Value on a constructor parameter.
      for _, p in ipairs(m.params) do
        for _, a in ipairs(p.annotations or {}) do
          add(a, { type = t, method = m })
        end
      end
    end
  end

  return out
end

---The string tokens of an annotation attribute, every element for arrays.
---@param ann java-tools.java.Annotation
---@param attr string
---@return java-tools.java.Token[][] one list of tokens per string value
function M.attribute(ann, attr)
  local v = ann.args[attr]

  if not v then
    return {}
  end

  local values = v.kind == 'array' and v.value or { v }
  local out = {}

  for _, item in ipairs(values) do
    if item.kind == 'string' and item.strings and #item.strings > 0 and not item.dynamic then
      out[#out + 1] = item.strings
    end
  end

  return out
end

return M
