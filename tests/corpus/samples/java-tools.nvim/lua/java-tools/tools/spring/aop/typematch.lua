---@mod java-tools.tools.spring.aop.typematch matching types against patterns
---
---@brief [[
---Answers whether a type pattern accepts a type, as true, false or nil when the
---project's sources can't tell. A library type is unknown, and so is the way a type
---variable is erased. The matcher keeps nil apart from false, so a pointcut is never
---called empty because of something it couldn't see.
---@brief ]]

local pattern = require('java-tools.tools.spring.aop.pointcut.pattern')
local scanner = require('java-tools.java.scanner')
local types = require('java-tools.tools.spring.aop.types')

local M = {}

---@class java-tools.aop.Ctx
---@field model java-tools.index.Model
---@field facts java-tools.aop.Facts
---@field file java-tools.java.File Where the expression is written, for names it uses.
---@field method? java-tools.java.Method The advice or pointcut method, for bound names.
---@field state { foreign: boolean, checked: table<table, boolean>, stack: table<table, boolean> }

---@param a boolean|nil
---@param b boolean|nil
---@return boolean|nil
function M.either(a, b)
  if a == true or b == true then
    return true
  end

  if a == nil or b == nil then
    return nil
  end

  return false
end

---@param a boolean|nil
---@param b boolean|nil
---@return boolean|nil
function M.both(a, b)
  if a == false or b == false then
    return false
  end

  if a == nil or b == nil then
    return nil
  end

  return true
end

---@param a boolean|nil
---@return boolean|nil
function M.negate(a)
  if a == nil then
    return nil
  end

  return not a
end

---The qualified name a literal pattern stands for.
---@param ctx java-tools.aop.Ctx
---@param p java-tools.aop.TypePattern
---@return string|nil
function M.literal(ctx, p)
  if p.simple then
    return types.qualify(ctx.model, ctx.file, p.body)
  end

  return p.body
end

---Whether a pattern's start names nothing the project declares, so a library type could be what it means.
---@param ctx java-tools.aop.Ctx
---@param p java-tools.aop.TypePattern
function M.check_foreign(ctx, p)
  if ctx.state.checked[p] then
    return
  end

  ctx.state.checked[p] = true

  local prefix = p.prefix

  if p.literal then
    prefix = M.literal(ctx, p)
  end

  if p.any or prefix == '' then
    return
  end

  if prefix == nil then
    ctx.state.foreign = true
    return
  end

  for _, list in pairs(ctx.model.types) do
    for _, entry in ipairs(list) do
      local q = entry.type.qualified

      if q == prefix or vim.startswith(q, prefix) then
        return
      end
    end
  end

  ctx.state.foreign = true
end

---Whether a pattern accepts a name, with `simple` standing in when only that is known.
---@param ctx java-tools.aop.Ctx
---@param p java-tools.aop.TypePattern
---@param q string|nil
---@param simple string
---@return boolean|nil
function M.named(ctx, p, q, simple)
  if p.any then
    return true
  end

  if p.literal then
    local pq = M.literal(ctx, p)

    if pq and q then
      return pq == q
    end

    if p.body:match('([^.]+)$') ~= simple then
      return false
    end

    return nil
  end

  if not q then
    return nil
  end

  return pattern.accepts(p, q)
end

---A library type can't extend a type the project declares.
local function library_cannot_match(ctx, p)
  local pq = p.literal and M.literal(ctx, p) or nil

  return pq ~= nil and types.entry(ctx.model, pq) ~= nil
end

---Whether a pattern accepts a class, or with `+` any of its supertypes.
---@param ctx java-tools.aop.Ctx
---@param p java-tools.aop.TypePattern
---@param q string|nil
---@param entry? java-tools.aop.Entry
---@param subtypes? boolean Treat the pattern as if it ended in `+`.
---@return boolean|nil
function M.typed(ctx, p, q, entry, subtypes)
  local result = M.named(ctx, p, q, q and scanner.simple(q) or '')

  if result == true or not (p.subtypes or subtypes) then
    return result
  end

  entry = entry or (q and types.entry(ctx.model, q))

  if not entry then
    if result == false and not library_cannot_match(ctx, p) then
      return nil
    end

    return result
  end

  local ancestors = types.ancestors(ctx.model, entry)

  for _, a in ipairs(ancestors.list) do
    result = M.either(result, M.named(ctx, p, a.q, a.simple))

    if result == true then
      return true
    end
  end

  if ancestors.open and result == false and not library_cannot_match(ctx, p) then
    return nil
  end

  return result
end

---Whether a pattern accepts a type written in a signature, like `List<Job>` or `int[]`.
---@param ctx java-tools.aop.Ctx
---@param p java-tools.aop.TypePattern
---@param typename string
---@param file java-tools.java.File Where the signature is written.
---@return boolean|nil
function M.declared(ctx, p, typename, file)
  if p.any then
    return not p.negated
  end

  local dims = select(2, typename:gsub('%[%]', '')) + (typename:match('%.%.%.$') and 1 or 0)
  local base = scanner.simple(typename)

  if dims ~= p.dims then
    return p.negated
  end

  local q = types.qualify(ctx.model, file, typename)

  if not q and base:match('^%u%d?$') then
    return nil
  end

  local result = M.typed(ctx, p, q)

  return p.negated and M.negate(result) or result
end

return M
