---@mod java-tools.tools.spring.aop.match which methods a pointcut applies to
---
---@brief [[
---Evaluates a pointcut against every method Spring AOP could intercept: the methods
---of the project's beans, inherited ones included. Spring AOP proxies beans only, so
---a class that isn't a bean never matches.
---
---Each method gets true, false or nil. Nil means the sources can't tell, like a library
---supertype or a runtime type test, and counts as a possible match. `foreign` is set
---when the pointcut names something the project doesn't declare, so an empty result
---isn't proof of anything.
---
---Results are kept per index generation.
---@brief ]]

local facts_mod = require('java-tools.tools.spring.aop.facts')
local parser = require('java-tools.tools.spring.aop.pointcut.parser')
local pattern = require('java-tools.tools.spring.aop.pointcut.pattern')
local joinpoints = require('java-tools.tools.spring.aop.joinpoints')
local scanner = require('java-tools.java.scanner')
local signature = require('java-tools.tools.spring.aop.signature')
local tm = require('java-tools.tools.spring.aop.typematch')
local types = require('java-tools.tools.spring.aop.types')

local M = {}

---@class java-tools.aop.Result
---@field hits { jp: java-tools.aop.JoinPoint, maybe: boolean }[]
---@field total integer Join points looked at.
---@field foreign boolean The pointcut names something the project doesn't declare.

---@type table<table, {
---  universe?: string,
---  partial?: table<table, table<table, table[]>>,
---  results: table<table, java-tools.aop.Result>
---}>
local cache = setmetatable({}, { __mode = 'k' })

---@param model java-tools.index.Model
local function state_of(model)
  cache[model] = cache[model] or { results = {} }

  return cache[model]
end

local evaluate

---@param ctx java-tools.aop.Ctx
---@param node java-tools.aop.Node
---@param jp java-tools.aop.JoinPoint
---@return boolean|nil
local function reference(ctx, node, jp)
  local found, status = facts_mod.resolve(ctx.model, ctx.facts, ctx.entry, node.name)

  if not found or ctx.state.stack[found] then
    ctx.state.foreign = ctx.state.foreign or status ~= 'ok'
    return nil
  end

  local ast = facts_mod.parse(found)

  if not ast then
    ctx.state.foreign = true
    return nil
  end

  ctx.state.stack[found] = true

  local inner = vim.tbl_extend('force', ctx, { file = found.entry.file, entry = found.entry, method = found.method })
  local result = evaluate(inner, ast, jp)

  ctx.state.stack[found] = nil

  return result
end

---Whether any annotation in `anns` is the one `p` names, or a bound parameter's type.
---@param ctx java-tools.aop.Ctx
---@param p java-tools.aop.TypePattern
---@param anns java-tools.java.Annotation[]
---@param file java-tools.java.File
---@return boolean|nil
local function annotated(ctx, p, anns, file)
  local want = signature.bound(ctx, p)

  if not want then
    return nil
  end

  local result = false

  for _, ann in ipairs(anns) do
    result = tm.either(result, tm.named(ctx, want, types.qualify(ctx.model, file, ann.qualified), ann.name))
  end

  return result
end

---@param ctx java-tools.aop.Ctx
---@param p java-tools.aop.TypePattern
---@param entry java-tools.aop.Entry
---@return boolean|nil
local function instance_of(ctx, p, entry)
  local want = signature.bound(ctx, p)

  if not want then
    return nil
  end

  tm.check_foreign(ctx, want)

  return tm.typed(ctx, want, entry.type.qualified, entry, true)
end

local DESIGNATORS = {
  execution = signature.execution,
  args = signature.args,
  ['@args'] = function(_, node, jp)
    return signature.annotated_args(node, jp)
  end,
  within = function(ctx, node, jp)
    tm.check_foreign(ctx, node.arg)

    local typed = tm.typed(ctx, node.arg, jp.decl.type.qualified, jp.decl)

    if node.arg.annotation then
      return tm.both(typed, annotated(ctx, node.arg.annotation, jp.decl.type.annotations, jp.decl.file))
    end

    return typed
  end,
  this = function(ctx, node, jp)
    return instance_of(ctx, node.arg, jp.entry)
  end,
  target = function(ctx, node, jp)
    return instance_of(ctx, node.arg, jp.entry)
  end,
  ['@annotation'] = function(ctx, node, jp)
    return annotated(ctx, node.arg, jp.method.annotations, jp.decl.file)
  end,
  ['@within'] = function(ctx, node, jp)
    return annotated(ctx, node.arg, jp.decl.type.annotations, jp.decl.file)
  end,
  ['@target'] = function(ctx, node, jp)
    return annotated(ctx, node.arg, jp.entry.type.annotations, jp.entry.file)
  end,
  bean = function(_, node, jp)
    node.pattern = node.pattern or pattern.compile(node.bean)

    return pattern.accepts(node.pattern, jp.bean.name)
  end,
}

---@param ctx java-tools.aop.Ctx
---@param node java-tools.aop.Node
---@param jp java-tools.aop.JoinPoint
---@return boolean|nil
evaluate = function(ctx, node, jp)
  if node.k == 'not' then
    return tm.negate(evaluate(ctx, node.x, jp))
  elseif node.k == 'ref' then
    return reference(ctx, node, jp)
  elseif node.k == 'des' then
    return DESIGNATORS[node.name](ctx, node, jp)
  end

  local left = evaluate(ctx, node.l, jp)

  if (node.k == 'and' and left == false) or (node.k == 'or' and left == true) then
    return left
  end

  local right = evaluate(ctx, node.r, jp)

  if node.k == 'and' then
    return tm.both(left, right)
  end

  return tm.either(left, right)
end

---@param model java-tools.index.Model
---@param advice java-tools.aop.Advice
---@return java-tools.aop.Ctx
local function context(model, advice)
  return {
    model = model,
    facts = facts_mod.of(model),
    file = advice.entry.file,
    entry = advice.entry,
    method = advice.method,
    state = { foreign = false, checked = {}, stack = { [advice] = true } },
  }
end

local ids = setmetatable({}, { __mode = 'k' })
local last_id = 0
---@type { universe: string, results: table<string, java-tools.aop.Result> }
local kept = { universe = '', results = {} }

---Names the beans' sources as they are now. It stays the same while only aspects are
---edited, since aspects aren't advised and the beans decide what a pointcut matches.
---@param model java-tools.index.Model
---@return string
local function universe(model)
  local state = state_of(model)

  if not state.universe then
    local list = {}

    for _, entries in pairs(model.types) do
      for _, e in ipairs(entries) do
        if not scanner.find(e.type.annotations, 'Aspect') then
          if not ids[e.file] then
            last_id = last_id + 1
            ids[e.file] = last_id
          end

          list[#list + 1] = ids[e.file]
        end
      end
    end

    table.sort(list)
    state.universe = table.concat(list, ',')
  end

  return state.universe
end

---Where the result of an advice is kept across index changes, nil when it depends on
---other advice through a named pointcut.
---@param advice java-tools.aop.Advice
---@return string|nil
local function keep_key(advice)
  local ast = facts_mod.parse(advice)
  local refs = false

  if ast then
    parser.walk(ast, function(node)
      refs = refs or node.k == 'ref'
    end)
  end

  if not ast or refs then
    return nil
  end

  local params = vim.tbl_map(function(p)
    return p.name .. ':' .. p.type
  end, advice.method.params)

  return table.concat({
    advice.text,
    advice.entry.type.qualified,
    table.concat(params, ','),
    advice.entry.file.package or '',
    table.concat(advice.entry.file.imports, ';'),
  }, '\0')
end

---The methods an advice or @Pointcut applies to.
---@param model java-tools.index.Model
---@param advice java-tools.aop.Advice
---@return java-tools.aop.Result
function M.run(model, advice)
  local points = joinpoints.of(model).list
  local state = state_of(model)
  local hit = state.results[advice]

  if hit then
    return hit
  end

  local key = keep_key(advice)
  local token = universe(model)

  if kept.universe ~= token then
    kept = { universe = token, results = {} }
  end

  if key and kept.results[key] then
    state.results[advice] = kept.results[key]
    return kept.results[key]
  end

  local result = { hits = {}, total = #points, foreign = false }
  state.results[advice] = result

  local ast = facts_mod.parse(advice)

  if not ast then
    result.foreign = true
    return result
  end

  local ctx = context(model, advice)

  for _, jp in ipairs(points) do
    local r = evaluate(ctx, ast, jp)

    if r ~= false then
      result.hits[#result.hits + 1] = { jp = jp, maybe = r == nil }
    end
  end

  result.foreign = ctx.state.foreign

  if key then
    kept.results[key] = result
  end

  return result
end

---The methods of one bean class an advice applies to, without looking at the others.
---@param model java-tools.index.Model
---@param advice java-tools.aop.Advice
---@param class java-tools.java.Type
---@return { jp: java-tools.aop.JoinPoint, maybe: boolean }[]
function M.hits_in(model, advice, class)
  local whole = cache[model] and cache[model].results[advice]

  if whole then
    return vim.tbl_filter(function(h)
      return h.jp.entry.type == class
    end, whole.hits)
  end

  local state = state_of(model)
  state.partial = state.partial or {}
  state.partial[advice] = state.partial[advice] or {}

  if not state.partial[advice][class] then
    local out = {}
    local ast = facts_mod.parse(advice)
    local ctx = ast and context(model, advice)

    for _, jp in ipairs(ast and joinpoints.of(model).by_class[class] or {}) do
      local r = evaluate(ctx, ast, jp)

      if r ~= false then
        out[#out + 1] = { jp = jp, maybe = r == nil }
      end
    end

    state.partial[advice][class] = out
  end

  return state.partial[advice][class]
end

return M
