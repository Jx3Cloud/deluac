---@mod java-tools.tools.concurrency.rules.reactor blocking calls in reactive code
---
---@brief [[
---A Reactor chain runs on a few event loop threads, so a call that waits blocks every
---request that thread serves. Reactor even throws from block() on its non-blocking
---threads. This finds blocking calls in the lambdas of Mono and Flux operators, and in
---methods that return a Mono or Flux:
---
---  block(), blockFirst(), blockLast(), blockOptional()
---  Thread.sleep and TimeUnit.sleep
---  JdbcTemplate, RestTemplate, EntityManager and the like, and blocking Spring Data
---  repositories (JpaRepository, CrudRepository, ...), by the declared type of the variable
---
---A statement with subscribeOn or publishOn is left alone, since that is the way to
---move blocking work to another scheduler. The quick fixes use it:
---
---  map(x -> a.block())            becomes  flatMap(x -> a)  (concatMap on a Flux)
---  map(x -> blocking(x))          becomes  flatMap(x -> Mono.fromCallable(() -> blocking(x))
---                                            .subscribeOn(Schedulers.boundedElastic()))
---  Mono.fromCallable(() -> ...)   gets  .subscribeOn(Schedulers.boundedElastic())
---@brief ]]

local analysis = require('java-tools.tools.concurrency.analysis')

local ERROR, WARN = analysis.ERROR, analysis.WARN

local M = {}

local OPERATORS = {
  map = true,
  flatMap = true,
  flatMapMany = true,
  flatMapSequential = true,
  concatMap = true,
  switchMap = true,
  filter = true,
  doOnNext = true,
  doOnSuccess = true,
  handle = true,
  fromCallable = true,
  fromSupplier = true,
  fromRunnable = true,
  defer = true,
}

local BLOCKERS = { block = true, blockFirst = true, blockLast = true, blockOptional = true }

local BLOCKING_TYPES = {
  JdbcTemplate = true,
  NamedParameterJdbcTemplate = true,
  JdbcClient = true,
  RestTemplate = true,
  RestClient = true,
  EntityManager = true,
}

local PUBLISHERS = { Mono = true, Flux = true, Publisher = true }

local IMPORTS = { 'reactor.core.publisher.Mono', 'reactor.core.scheduler.Schedulers' }

---Whether a declared variable type is a blocking Spring Data repository.
---@param f java-tools.concurrency.File
---@param simple string
---@return boolean
local function blocking_repository(f, simple)
  local idx = require('java-tools.java.index')

  if not idx.is_built(f.root) then
    return false
  end

  for _, r in ipairs(idx.model(f.root).repositories) do
    if r.type.name == simple and not r.reactive then
      return true
    end
  end

  return false
end

---The name of a blocking call at token `k`, when token `k` starts one.
---@param f java-tools.concurrency.File
---@param k integer
---@param types table<string, string>
---@return string|nil label, integer|nil last token of the call
local function blocking_at(f, k, types)
  local name = f:name(k)

  if not name or f:is(k - 1, '.') then
    if name and BLOCKERS[name] and f:is(k + 1, '(') and f:pair(k + 1) then
      return name .. '()', f:pair(k + 1)
    end

    return nil
  end

  if
    (name == 'Thread' and f:seq(k + 1, '.', 'sleep', '(')) or (name == 'TimeUnit' and f:seq(k + 3, '.', 'sleep', '('))
  then
    return 'sleep()', f:pair(k + (name == 'Thread' and 3 or 5))
  end

  local ty = types[name]

  if
    ty
    and f:is(k + 1, '.')
    and f:name(k + 2)
    and f:is(k + 3, '(')
    and (BLOCKING_TYPES[ty] or blocking_repository(f, ty))
  then
    return ('%s.%s()'):format(name, f:name(k + 2)), f:pair(k + 3)
  end
end

---Whether the statement is a Mono or a Flux chain, by the first of the two it names,
---as the type `Mono.` or as the declared type of a variable.
---@param f java-tools.concurrency.File
---@param first integer
---@param last integer
---@return 'Mono'|'Flux'|nil
local function publisher_kind(f, first, last)
  for s = first, last do
    local name = f:name(s)
    local kind = name
      and ((name == 'Mono' or name == 'Flux') and name or (not f:is(s - 1, '.') and f:type_before(name, s)))

    if kind == 'Mono' or kind == 'Flux' then
      return kind
    end
  end
end

---Whether the call at token `k` runs in reactive code: in an operator's lambda of a
---statement that has a Mono or Flux, or in a method that returns a publisher.
---@param f java-tools.concurrency.File
---@param k integer
---@return integer|nil operator the operator call's name token, or 0 for a publisher method
local function reactive_context(f, k)
  for _, open in ipairs(f:enclosing_parens(k)) do
    local name = f:name(open - 1)

    if name and OPERATORS[name] and f:is(open - 2, '.') and publisher_kind(f, f:stmt(open - 1)) then
      return open - 1
    end
  end

  local method = f:method_of(k)
  local returns = method and method.type and method.type:match('^[%w_]+')

  if returns and PUBLISHERS[returns] then
    return 0
  end
end

---Whether the statement of token `i` has subscribeOn or publishOn, which moves the
---work off the event loop.
---@param f java-tools.concurrency.File
---@param i integer
---@return boolean
local function scheduled(f, i)
  local first, last = f:stmt(i)

  for s = first, last do
    if f:is(s, 'subscribeOn') or f:is(s, 'publishOn') then
      return true
    end
  end

  return false
end

---Whether the statement chain of the operator is a Flux.
---@param f java-tools.concurrency.File
---@param operator integer
---@return boolean
local function is_flux(f, operator)
  return publisher_kind(f, f:stmt(operator)) == 'Flux'
end

---Edits that put raw import edits on the file.
---@param f java-tools.concurrency.File
---@return table[]
local function import_edits(f)
  return vim.tbl_map(function(e)
    return { raw = e }
  end, require('java-tools.java.imports').edits(f.lines, IMPORTS))
end

---The fix for a blocking call inside `map(x -> ...)` or `Mono.fromCallable(...)`, or nil.
---@param f java-tools.concurrency.File
---@param operator integer name token of the operator
---@param k integer
---@param last integer last token of the blocking call
---@return { title: string, edits: table[] }|nil
local function fix_for(f, operator, k, last)
  local name = f:name(operator)
  local open = operator + 1
  local close = f:pair(open)

  if not close then
    return nil
  end

  if name == 'fromCallable' or name == 'fromSupplier' then
    local edits = import_edits(f)
    table.insert(
      edits,
      1,
      { s = f.toks[close].e + 1, e = f.toks[close].e + 1, text = '.subscribeOn(Schedulers.boundedElastic())' }
    )

    return { title = 'Run on Schedulers.boundedElastic()', edits = edits }
  end

  local args = f:args(open)
  local body

  if name == 'map' and #args == 1 then
    for s = args[1][1], args[1][2] do
      if f:is(s, '->') then
        body = s + 1
        break
      end
    end
  end

  if not body or f:is(body, '{') then
    return nil
  end

  local flat = is_flux(f, operator) and 'concatMap' or 'flatMap'

  if f:name(k) == 'block' and last == args[1][2] and f:is(k - 1, '.') then
    return {
      title = ('Chain with %s instead of blocking'):format(flat),
      edits = { f:replace(operator, operator, flat), { s = f.toks[k - 1].s, e = f.toks[last].e + 1, text = '' } },
    }
  end

  local edits = import_edits(f)
  table.insert(edits, 1, f:replace(operator, operator, flat))
  table.insert(edits, 2, { s = f.toks[body].s, e = f.toks[body].s, text = 'Mono.fromCallable(() -> ' })
  table.insert(
    edits,
    3,
    { s = f.toks[args[1][2]].e + 1, e = f.toks[args[1][2]].e + 1, text = ').subscribeOn(Schedulers.boundedElastic())' }
  )

  return { title = ('Run on Schedulers.boundedElastic() with %s'):format(flat), edits = edits }
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}

  if not f:names().Mono and not f:names().Flux then
    return out
  end

  local types = f:types()
  local seen = {}

  for k = 1, #f.toks do
    local label, last = blocking_at(f, k, types)

    if label and not seen[k] then
      seen[k] = true
      local operator = reactive_context(f, k)

      if operator and not scheduled(f, operator > 0 and operator or k) then
        local severity = label:match('^block') and ERROR or WARN
        local fix = operator > 0 and fix_for(f, operator, k, last) or nil

        out[#out + 1] = f:problem(
          k,
          last,
          severity,
          'reactor-blocking',
          (
            '%s blocks a Reactor thread. Event loop threads serve many requests, so wait with a Mono or Flux, or '
            .. 'move the call to Schedulers.boundedElastic() with subscribeOn.'
          ):format(label),
          fix
        )
      end
    end
  end

  return out
end

return M
