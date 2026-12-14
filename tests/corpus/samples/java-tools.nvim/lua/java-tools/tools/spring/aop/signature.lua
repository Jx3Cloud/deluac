---@mod java-tools.tools.spring.aop.signature method signatures against patterns
---
---@brief [[
---The designators that look at a method's own declaration: `execution` with its
---modifiers, return type, declaring type, name, parameters and throws clause, and
---`args` and `@args`, which are about the arguments at run time. Those can only be
---judged from the declared types, so a declared type that might hide a matching one
---gives nil.
---@brief ]]

local pattern = require('java-tools.tools.spring.aop.pointcut.pattern')
local scanner = require('java-tools.java.scanner')
local tm = require('java-tools.tools.spring.aop.typematch')
local types = require('java-tools.tools.spring.aop.types')

local M = {}

---@class java-tools.aop.JoinPoint
---@field bean java-tools.spring.Bean
---@field entry java-tools.aop.Entry The bean's class.
---@field decl java-tools.aop.Entry The class that declares the method.
---@field method java-tools.java.Method

local FINAL_TYPES = {}

for name in ([[String Integer Long Double Float Short Byte Boolean Character]]):gmatch('%S+') do
  FINAL_TYPES['java.lang.' .. name] = true
end

---Matches patterns against a list, where `..` takes any number of items.
---@param items java-tools.aop.Param[]
---@param list table[]
---@param test fun(item: java-tools.aop.Param, element: table): boolean|nil
---@return boolean|nil
local function sequence(items, list, test)
  local plain = true

  for _, item in ipairs(items) do
    if item.dots then
      plain = false
      break
    end
  end

  if plain then
    if #items ~= #list then
      return false
    end

    local result = true

    for i, item in ipairs(items) do
      local here = test(item, list[i])

      if here == false then
        return false
      end

      result = tm.both(result, here)
    end

    return result
  end

  local memo = {}

  local function at(pi, li)
    local key = pi * 1000 + li

    if memo[key] then
      return memo[key][1]
    end

    local result
    local item = items[pi]

    if not item then
      result = li > #list
    elseif item.dots then
      result = false

      for k = li, #list + 1 do
        result = tm.either(result, at(pi + 1, k))

        if result == true then
          break
        end
      end
    elseif li > #list then
      result = false
    else
      local here = test(item, list[li])

      if here == false then
        result = false
      else
        result = tm.both(here, at(pi + 1, li + 1))
      end
    end

    memo[key] = { result }

    return result
  end

  return at(1, 1)
end

---The pattern for a name bound to a parameter of the advice, like `audited` in
---`@annotation(audited)`, or the pattern itself. False when the parameter's type is unknown.
---@param ctx java-tools.aop.Ctx
---@param p java-tools.aop.TypePattern
---@return java-tools.aop.TypePattern|false
function M.bound(ctx, p)
  for _, param in ipairs(ctx.method and ctx.method.params or {}) do
    if p.simple and param.name == p.body then
      local q = types.qualify(ctx.model, ctx.file, param.type)

      return q and pattern.compile(q, p.negated) or false
    end
  end

  return p
end

---Whether `p` could still be matched by a more specific type than the declared one.
---@param ctx java-tools.aop.Ctx
---@param p java-tools.aop.TypePattern
---@param typename string
---@param file java-tools.java.File
---@return boolean|nil
local function narrower(ctx, p, typename, file)
  local q = types.qualify(ctx.model, file, typename)

  if types.PRIMITIVES[typename] or (q and FINAL_TYPES[q]) then
    return false
  end

  local declared = q and types.entry(ctx.model, q)

  if not p.literal then
    return nil
  end

  local pq = tm.literal(ctx, p)
  local entry = pq and types.entry(ctx.model, pq)

  if not entry then
    -- A library type can't extend a class of the project.
    return (declared and false) or nil
  end

  local ancestors = types.ancestors(ctx.model, entry)

  for _, a in ipairs(ancestors.list) do
    if (q and a.q == q) or (not q and a.simple == scanner.simple(typename)) then
      return nil
    end
  end

  if ancestors.open and not declared then
    return nil
  end

  return false
end

---@param ctx java-tools.aop.Ctx
---@param node java-tools.aop.Node
---@param jp java-tools.aop.JoinPoint
---@return boolean|nil
function M.args(ctx, node, jp)
  return sequence(node.params, jp.method.params, function(item, param)
    local p = M.bound(ctx, item.pattern)

    if not p then
      return nil
    end

    local sub

    if p == item.pattern then
      item.subtyped = item.subtyped or vim.tbl_extend('force', p, { subtypes = true })
      sub = item.subtyped
    else
      sub = vim.tbl_extend('force', p, { subtypes = true })
    end

    local result = tm.declared(ctx, sub, param.type, jp.decl.file)

    if result == false then
      return narrower(ctx, p, param.type, jp.decl.file)
    end

    return result
  end)
end

---@param node java-tools.aop.Node
---@param jp java-tools.aop.JoinPoint
---@return boolean|nil
function M.annotated_args(node, jp)
  return sequence(node.params, jp.method.params, function(_, param)
    if types.PRIMITIVES[param.type] then
      return false
    end

    return nil
  end)
end

---Whether a method of `entry` has the same name and parameter count as `method`.
---@param entry java-tools.aop.Entry
---@param method java-tools.java.Method
---@return boolean
local function declares(entry, method)
  for _, m in ipairs(entry.type.methods) do
    if m.name == method.name and #m.params == #method.params then
      return true
    end
  end

  return false
end

---The declaring type pattern of `execution`: the class that declares the method, or
---any type above it that declares the same method, which this one overrides.
---@param ctx java-tools.aop.Ctx
---@param p java-tools.aop.TypePattern
---@param jp java-tools.aop.JoinPoint
---@return boolean|nil
local function declaring(ctx, p, jp)
  tm.check_foreign(ctx, p)

  local result = tm.typed(ctx, p, jp.decl.type.qualified, jp.decl)

  for _, a in ipairs(types.ancestors(ctx.model, jp.entry).list) do
    if result == true then
      break
    end

    if a.entry and a.entry ~= jp.decl and declares(a.entry, jp.method) then
      result = tm.either(result, tm.typed(ctx, p, a.q, a.entry))
    end
  end

  return result
end

---@param jp java-tools.aop.JoinPoint
---@param mod { name: string, negated: boolean }
---@return boolean
local function has_modifier(jp, mod)
  local m = jp.method.modifiers
  local implicit = mod.name == 'public' and jp.decl.type.kind == 'interface' and not m.private
  local has = (m[mod.name] or implicit) and true or false

  return has ~= mod.negated
end

---@param ctx java-tools.aop.Ctx
---@param p java-tools.aop.TypePattern
---@param jp java-tools.aop.JoinPoint
---@param throws string[]
local function thrown(ctx, p, jp, throws)
  local any = false

  for _, name in ipairs(throws) do
    local r = tm.declared(ctx, vim.tbl_extend('force', p, { negated = false }), name, jp.decl.file)
    any = tm.either(any, r)
  end

  return p.negated and tm.negate(any) or any
end

---@param ctx java-tools.aop.Ctx
---@param node java-tools.aop.Node
---@param jp java-tools.aop.JoinPoint
---@return boolean|nil
function M.execution(ctx, node, jp)
  local m = jp.method

  for _, mod in ipairs(node.mods) do
    if not has_modifier(jp, mod) then
      return false
    end
  end

  if not pattern.accepts(node.method, m.name) then
    return false
  end

  local result = tm.declared(ctx, node.ret, m.type or 'void', jp.decl.file)

  if result == false then
    return false
  end

  result = tm.both(
    result,
    sequence(node.params, m.params, function(item, param)
      return tm.declared(ctx, item.pattern, param.type, jp.decl.file)
    end)
  )

  if node.decl and result ~= false then
    result = tm.both(result, declaring(ctx, node.decl, jp))
  end

  for _, p in ipairs(node.throws) do
    if result == false then
      break
    end

    result = tm.both(result, thrown(ctx, p, jp, m.throws or {}))
  end

  return result
end

return M
