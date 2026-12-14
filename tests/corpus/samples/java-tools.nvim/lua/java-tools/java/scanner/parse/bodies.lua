---@mod java-tools.java.scanner.parse.bodies Method body scanner
---
---@brief [[
---Skips a method body, keeping what tools need from it: returned string literals and the
---attributes added to a model.
---@brief ]]

local M = {}

---Tokens of a call's argument that starts at `k`, up to the closing `)`. With `single`, a `,`
---outside nested calls means there is more than one argument and nothing is returned.
---@param toks java-tools.java.Token[]
---@param n integer
---@param k integer
---@param single boolean
---@return string[]|nil
local function call_expr(toks, n, k, single)
  local expr, d = {}, 0

  while k <= n do
    local tk = toks[k]

    if tk.v == '(' then
      d = d + 1
    elseif tk.v == ')' then
      if d == 0 then
        break
      end

      d = d - 1
    elseif single and tk.v == ',' and d == 0 then
      return nil
    end

    expr[#expr + 1] = tk.v
    k = k + 1
  end

  return expr
end

---An `addAttribute(` style call whose `(` is at `p + 1`. Keeps the attribute name and its
---expression, so the type can be guessed later.
---@param method java-tools.java.Method
---@param toks java-tools.java.Token[]
---@param n integer
---@param p integer
local function model_call(method, toks, n, p)
  local arg = toks[p + 2]

  if arg and arg.t == 'string' then
    local expr = {}

    if toks[p + 3] and toks[p + 3].v == ',' then
      expr = call_expr(toks, n, p + 4, false)
    end

    method.model[#method.model + 1] = arg.v
    method.model_exprs = method.model_exprs or {}
    method.model_exprs[arg.v] = table.concat(expr, ' ')
  elseif arg then
    -- addObject(owner): Spring names the attribute after the value's type, so
    -- keep the expression for the type to be guessed later.
    local expr = call_expr(toks, n, p + 2, true)

    if expr and #expr > 0 then
      method.unnamed_model = method.unnamed_model or {}
      method.unnamed_model[#method.unnamed_model + 1] = table.concat(expr, ' ')
    end
  end
end

---Skips the body that starts at the current `{`.
---@param st java-tools.java.scanner.State
---@param method java-tools.java.Method
function M.scan_body(st, method)
  local toks, n, p = st.toks, st.n, st.p
  local depth = 0
  local first = p

  while p <= n do
    local t = toks[p]

    if t.t == 'op' then
      if t.v == '{' then
        depth = depth + 1
      elseif t.v == '}' then
        depth = depth - 1

        if depth == 0 then
          method.body_s = toks[first].s
          method.body_e = t.e
          st.p = p + 1

          return
        end
      end
    elseif t.t == 'ident' then
      local v = t.v

      if v == 'return' then
        local nx = toks[p + 1]

        if nx and nx.t == 'string' then
          method.returns[#method.returns + 1] = nx.v
        end
      elseif
        v == 'ModelAndView'
        and toks[p - 1]
        and toks[p - 1].v == 'new'
        and toks[p + 1]
        and toks[p + 1].v == '('
      then
        -- The view of a ModelAndView, returned right away or built up first.
        local arg = toks[p + 2]

        if arg and arg.t == 'string' then
          method.returns[#method.returns + 1] = arg.v
        end
      elseif
        (v == 'addAttribute' or v == 'addObject' or v == 'addFlashAttribute')
        and toks[p + 1]
        and toks[p + 1].v == '('
      then
        model_call(method, toks, n, p)
      elseif v == 'setViewName' and toks[p + 2] and toks[p + 2].t == 'string' then
        method.returns[#method.returns + 1] = toks[p + 2].v
      end
    end

    p = p + 1
  end

  st.p = p
  method.body_s = toks[first] and toks[first].s
  method.body_e = toks[n] and toks[n].e
end

return M
