---@mod java-tools.tools.concurrency.rules.scopes structured concurrency scopes in a file
---
---@brief [[
---Finds the scopes a file opens in a try-with-resources header, in the old shape
---(`new StructuredTaskScope.ShutdownOnFailure()`, Java 21 to 24) and the new one
---(`StructuredTaskScope.open(...)`, Java 25 on, JEP 505), with the calls made on each.
---@brief ]]

local M = {}

---@class java-tools.concurrency.Scope
---@field name string Variable name.
---@field name_i integer Token of the variable name.
---@field kind 'failure'|'success'|'open'|'custom'
---@field type_first integer First token of the resource, where its declared type starts.
---@field init_first integer First token of the initializer.
---@field init_last integer Last token of the initializer.
---@field no_args boolean The constructor or open() takes no arguments.
---@field body_open integer
---@field body_close integer
---@field close integer The `)` of the try header.
---@field calls { method: string, i: integer, name_i: integer }[] `scope.method(` calls in the body.
---@field escapes boolean The scope is used other than by calling a method on it.

---@param f java-tools.concurrency.File
---@param first integer
---@param last integer
---@return java-tools.concurrency.Scope|nil
local function resource(f, first, last)
  local eq

  for k = first, last do
    if f:is(k, '=') then
      eq = k
      break
    elseif f:is(k, '(') or f:is(k, '{') then
      return nil
    end
  end

  local name = eq and f:name(eq - 1)

  if not name then
    return nil
  end

  local init = eq + 1

  if f:is(init, 'new') then
    init = init + 1
  end

  local creating = f:is(eq + 1, 'new')

  if not f:is(init, 'StructuredTaskScope') then
    return nil
  end

  local kind, open = 'custom'

  if f:is(init + 1, '.') and creating then
    local nested = f:name(init + 2)
    kind = nested == 'ShutdownOnFailure' and 'failure' or nested == 'ShutdownOnSuccess' and 'success' or 'custom'
    open = init + 3
  elseif f:is(init + 1, '.') and f:is(init + 2, 'open') then
    kind, open = 'open', init + 3
  else
    open = init + 1
  end

  if f:is(open, '<') then
    open = (f:generic_end(open) or open) + 1
  end

  if not f:is(open, '(') or not f:pair(open) then
    return nil
  end

  return {
    name = name,
    name_i = eq - 1,
    kind = kind,
    type_first = first,
    init_first = eq + 1,
    init_last = f:pair(open),
    no_args = f:pair(open) == open + 1,
    calls = {},
    escapes = false,
  }
end

---Records the calls made on `scope` in its body.
---@param f java-tools.concurrency.File
---@param scope java-tools.concurrency.Scope
local function read_uses(f, scope)
  for k = scope.body_open + 1, scope.body_close - 1 do
    if f:name(k) == scope.name and not f:is(k - 1, '.') then
      if f:is(k + 1, '.') and f:name(k + 2) and f:is(k + 3, '(') then
        scope.calls[#scope.calls + 1] = { method = f:name(k + 2), i = k + 2, name_i = k }
      else
        scope.escapes = true
      end
    end
  end
end

---Every scope the file opens in a try-with-resources header.
---@param f java-tools.concurrency.File
---@return java-tools.concurrency.Scope[]
function M.of(f)
  if f.scope_list then
    return f.scope_list
  end

  f.scope_list = {}

  if not f:names().StructuredTaskScope then
    return f.scope_list
  end

  for i = 1, #f.toks do
    if f:is(i, 'try') and f:is(i + 1, '(') and f:pair(i + 1) then
      local close = f:pair(i + 1)
      local first, k = i + 2, i + 2

      while k <= close do
        if f:is(k, ';') or k == close then
          local scope = k > first and resource(f, first, k - 1)

          if scope and f:is(close + 1, '{') and f:pair(close + 1) then
            scope.close, scope.body_open, scope.body_close = close, close + 1, f:pair(close + 1)
            read_uses(f, scope)
            f.scope_list[#f.scope_list + 1] = scope
          end

          first = k + 1
        elseif (f:is(k, '(') or f:is(k, '{')) and f:pair(k) then
          k = f:pair(k)
        end

        k = k + 1
      end
    end
  end

  return f.scope_list
end

---The calls of `scope` named `method`.
---@param scope java-tools.concurrency.Scope
---@param method string
---@return { method: string, i: integer, name_i: integer }[]
function M.calls(scope, method)
  return vim.tbl_filter(function(c)
    return c.method == method
  end, scope.calls)
end

return M
