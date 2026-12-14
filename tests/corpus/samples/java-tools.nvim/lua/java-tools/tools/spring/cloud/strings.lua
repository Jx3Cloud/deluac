---@mod java-tools.tools.spring.cloud.strings what the string under the cursor is
---
---@brief [[
---Service names, topics and paths live in Java strings. This tells which one the
---cursor is in: an annotation argument like `@KafkaListener(topics = "orders")`, or
---a call argument like `kafkaTemplate.send("orders", event)`.
---@brief ]]

local lsputil = require('java-tools.java.lsputil')

local M = {}

---@class java-tools.cloud.AnnotationString
---@field ann java-tools.java.Annotation
---@field key string The argument, like `topics`.
---@field token java-tools.java.Token The string token under the cursor.
---@field type java-tools.java.Type The type the annotation sits in.
---@field method? java-tools.java.Method The method it is on, when not on the type.

---@class java-tools.cloud.CallString
---@field name string The method called, like `send`.
---@field receiver string|nil What it is called on, like `kafkaTemplate`.
---@field arg integer 1-based argument index.
---@field token java-tools.java.Token

---@param token java-tools.java.Token
---@param offset integer
---@return boolean
local function inside(token, offset)
  return token.vs ~= nil and offset >= token.vs and offset <= token.e
end

---@param value java-tools.java.Value|nil
---@param offset integer
---@return java-tools.java.Token|nil
local function token_in(value, offset)
  if not value then
    return nil
  end

  for _, t in ipairs(value.strings or {}) do
    if inside(t, offset) then
      return t
    end
  end

  if value.kind == 'array' then
    for _, item in ipairs(value.value) do
      local t = token_in(item, offset)

      if t then
        return t
      end
    end
  end
end

---@param anns java-tools.java.Annotation[]
---@param offset integer
---@return java-tools.java.Annotation|nil, string|nil, java-tools.java.Token|nil
local function in_annotations(anns, offset)
  for _, a in ipairs(anns) do
    if offset >= a.s and offset <= a.e then
      for key, value in pairs(a.args) do
        local t = token_in(value, offset)

        if t then
          return a, key, t
        end
      end
    end
  end
end

---The cursor's 1-based byte offset in the buffer.
---@param ctx java-tools.server.Ctx
---@return integer
function M.offset(ctx)
  return lsputil.cursor_offset(ctx, ctx.starts)
end

---The annotation string argument under the cursor, or nil.
---@param ctx java-tools.server.Ctx
---@return java-tools.cloud.AnnotationString|nil
function M.annotation_at(ctx)
  if not lsputil.maybe_in_string(ctx) then
    return nil
  end

  local file = require('java-tools.java.index').file(ctx.path)

  if not file then
    return nil
  end

  local offset = M.offset(ctx)

  for _, t in ipairs(file.all_types) do
    local a, key, tok = in_annotations(t.annotations, offset)

    if a then
      return { ann = a, key = key, token = tok, type = t }
    end

    for _, m in ipairs(t.methods) do
      a, key, tok = in_annotations(m.annotations, offset)

      if a then
        return { ann = a, key = key, token = tok, type = t, method = m }
      end
    end
  end
end

---Reads the call around token `i`: its name, receiver and which argument it is.
---@param toks java-tools.java.Token[]
---@param i integer index of a string token
---@return string|nil name, string|nil receiver, integer arg
function M.call_around(toks, i)
  local depth, arg = 0, 1

  for j = i - 1, 1, -1 do
    local t = toks[j]

    if t.v == ')' or t.v == ']' or t.v == '}' then
      depth = depth + 1
    elseif t.v == '(' or t.v == '[' or t.v == '{' then
      if depth == 0 then
        if t.v ~= '(' then
          return nil, nil, arg
        end

        local name = toks[j - 1]

        if not name or name.t ~= 'ident' then
          return nil, nil, arg
        end

        local receiver = toks[j - 2]
            and toks[j - 2].v == '.'
            and toks[j - 3]
            and toks[j - 3].t == 'ident'
            and toks[j - 3].v
          or nil

        return name.v, receiver, arg
      end

      depth = depth - 1
    elseif t.v == ',' and depth == 0 then
      arg = arg + 1
    elseif t.v == ';' and depth == 0 then
      return nil, nil, arg
    end
  end

  return nil, nil, arg
end

---The call argument string under the cursor, or nil.
---@param ctx java-tools.server.Ctx
---@return java-tools.cloud.CallString|nil
function M.call_at(ctx)
  if not lsputil.maybe_in_string(ctx) then
    return nil
  end

  local toks = ctx.tokens
  local offset = M.offset(ctx)

  for i, t in ipairs(toks) do
    if t.t == 'string' and inside(t, offset) then
      local name, receiver, arg = M.call_around(toks, i)

      if name then
        return { name = name, receiver = receiver, arg = arg, token = t }
      end

      return nil
    elseif t.s > offset then
      return nil
    end
  end
end

---LSP range of a string token's content, for completion edits.
---@param ctx java-tools.server.Ctx
---@param token java-tools.java.Token
---@return lsp.Range
function M.content_range(ctx, token)
  local starts = ctx.starts

  return lsputil.range(starts, ctx.lines, token.vs, token.e)
end

return M
