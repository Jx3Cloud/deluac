---@mod java-tools.tools.spring.aop.advice checks of aspects and their advice
---
---@brief [[
---Problems in how aspects are written, apart from the pointcut: an @Aspect that isn't
---a bean, an @Around that never calls `proceed()` or returns something else, a
---`returning` or `throwing` name that no parameter has, and a call from inside a bean
---to one of its own advised methods, which goes straight to the object and past the
---proxy.
---@brief ]]

local match = require('java-tools.tools.spring.aop.match')
local scanner = require('java-tools.java.scanner')

local M = {}

local severity = vim.diagnostic.severity

-- Parameter the fix adds for each attribute, with its type.
local BINDINGS = {
  AfterReturning = { attr = 'returning', type = 'Object' },
  AfterThrowing = { attr = 'throwing', type = 'Throwable' },
}

---@param env java-tools.aop.Env
---@return java-tools.aop.Problem[]
local function aspects(env)
  local out = {}
  local beans = {}

  for _, b in ipairs(require('java-tools.tools.spring.beans.graph').of(env.model).beans) do
    beans[b.type] = true
  end

  for _, entry in ipairs(env.entries) do
    local t = entry.type
    local ann = scanner.find(t.annotations, 'Aspect')

    if ann and not beans[t.name] then
      local at = env.ctx.text:sub(1, ann.s - 1):match('.*\n()') or 1
      local indent = env.ctx.text:sub(at):match('^[ \t]*')

      out[#out + 1] = {
        s = ann.s,
        e = ann.e,
        severity = severity.WARN,
        code = 'aop.aspect-not-bean',
        message = ('%s is an @Aspect but not a bean, so Spring never applies it. Add @Component to it.'):format(t.name),
        fix = {
          title = 'Add @Component to ' .. t.name,
          edits = { { s = at, e = at, text = indent .. '@Component\n' } },
          imports = { 'org.springframework.stereotype.Component' },
        },
      }
    end
  end

  return out
end

---The text of a method body, and where it starts in the buffer.
---@param text string
---@param method java-tools.java.Method
---@return java-tools.java.Token[]|nil, integer
local function body(text, method)
  if not method.body_s then
    return nil, 0
  end

  return scanner.tokenize(text:sub(method.body_s, method.body_e)), method.body_s - 1
end

---Names `proceed()` is assigned to, like `result` in `Object result = pjp.proceed();`.
---@param toks java-tools.java.Token[]
---@return table<string, boolean> assigned, boolean called
local function proceeded(toks)
  local assigned, called = {}, false

  for i, t in ipairs(toks) do
    if t.v == 'proceed' and toks[i + 1] and toks[i + 1].v == '(' then
      called = true

      for j = i - 1, 1, -1 do
        local x = toks[j]

        if x.v == ';' or x.v == '{' or x.v == '}' then
          break
        elseif x.v == '=' and toks[j - 1] and toks[j - 1].t == 'ident' then
          assigned[toks[j - 1].v] = true
          break
        end
      end
    end
  end

  return assigned, called
end

---The `return` tokens of a body that don't give back what `proceed()` gave.
---@param toks java-tools.java.Token[]
---@param assigned table<string, boolean>
---@return java-tools.java.Token[] strays, integer returns
local function strays(toks, assigned)
  local out, count = {}, 0

  for i, t in ipairs(toks) do
    if t.t == 'ident' and t.v == 'return' then
      count = count + 1
      local ok = false
      local j = i + 1

      while toks[j] and toks[j].v ~= ';' do
        ok = ok or toks[j].v == 'proceed' or assigned[toks[j].v] == true
        j = j + 1
      end

      if not ok then
        out[#out + 1] = t
      end
    end
  end

  return out, count
end

---@param env java-tools.aop.Env
---@param advice java-tools.aop.Advice
---@return java-tools.aop.Problem[]
local function around(env, advice)
  local m = advice.method
  local toks, base = body(env.ctx.text, m)

  if not toks then
    return {}
  end

  local assigned, called = proceeded(toks)

  if not called then
    return {
      {
        s = m.s,
        e = m.s + #m.name - 1,
        severity = severity.WARN,
        code = 'aop.around-no-proceed',
        message = ('%s never calls proceed(), so the advised method never runs'):format(m.name),
      },
    }
  end

  if m.type == 'void' then
    return {}
  end

  local bad, count = strays(toks, assigned)

  if #bad == 0 or #bad < count then
    return {}
  end

  return {
    {
      s = base + bad[1].s,
      e = base + bad[1].e,
      severity = severity.WARN,
      code = 'aop.around-return',
      message = "This doesn't return what proceed() gives, so the caller never gets the advised method's result",
    },
  }
end

---`returning` and `throwing` need a parameter of that name.
---@param env java-tools.aop.Env
---@param advice java-tools.aop.Advice
---@return java-tools.aop.Problem[]
local function binding(env, advice)
  local spec = BINDINGS[advice.kind]
  local value = spec and advice.ann.args[spec.attr]
  local token = value and value.kind == 'string' and value.strings and value.strings[1]

  if not token or token.v == '' then
    return {}
  end

  for _, p in ipairs(advice.method.params) do
    if p.name == token.v then
      return {}
    end
  end

  local text = env.ctx.text
  local _, close = text:find('%b()', advice.method.s)
  local empty = close and text:sub(advice.method.s, close):match('%(%s*%)$') ~= nil
  local decl = ('%s %s'):format(spec.type, token.v)

  return {
    {
      s = token.vs,
      e = token.vs + #token.v - 1,
      severity = severity.ERROR,
      code = 'aop.binding-param',
      message = ('%s names a parameter, but %s has no parameter called %s'):format(
        spec.attr,
        advice.method.name,
        token.v
      ),
      fix = close and {
        title = ("Add parameter '%s'"):format(decl),
        edits = { { s = close, e = close, text = (empty and '' or ', ') .. decl } },
      } or nil,
    },
  }
end

---How many arguments the call whose `(` is at `open` passes.
---@param toks java-tools.java.Token[]
---@param open integer
---@return integer
local function arguments(toks, open)
  local depth, count = 0, 0

  for i = open, #toks do
    local v = toks[i].t == 'op' and toks[i].v

    if v == '(' or v == '[' or v == '{' then
      depth = depth + 1
    elseif v == ')' or v == ']' or v == '}' then
      depth = depth - 1

      if depth == 0 then
        return count
      end
    elseif v == ',' and depth == 1 then
      count = count + 1
    elseif depth == 1 and count == 0 then
      count = 1
    end
  end

  return count
end

---Unqualified calls and `this.` calls inside the methods of a class.
---@param env java-tools.aop.Env
---@param entry java-tools.aop.Entry
---@return { name: string, args: integer, s: integer, e: integer }[]
local function own_calls(env, entry)
  local out = {}

  for _, method in ipairs(entry.type.methods) do
    local toks, base = body(env.ctx.text, method)

    for i, t in ipairs(toks or {}) do
      local before = toks[i - 1]
      local own = not before or before.v ~= '.' or (toks[i - 2] and toks[i - 2].v == 'this')

      if t.t == 'ident' and own and toks[i + 1] and toks[i + 1].v == '(' and not (before and before.v == 'new') then
        out[#out + 1] = { name = t.v, args = arguments(toks, i + 1), s = base + t.s, e = base + t.e }
      end
    end
  end

  return out
end

---The interceptable methods of a bean class that some advice applies for certain.
---@param env java-tools.aop.Env
---@param class java-tools.java.Type
---@return table<string, { count: integer, label: string }[]>
local function advised_methods(env, class)
  local advised = {}

  for _, advice in ipairs(env.facts.advices) do
    if advice.kind ~= 'Pointcut' and advice.aspect then
      for _, hit in ipairs(match.hits_in(env.model, advice, class)) do
        local m = hit.jp.method.modifiers

        if not hit.maybe and not (m.private or m.static or m.final) then
          local name = hit.jp.method.name
          advised[name] = advised[name] or {}
          table.insert(advised[name], { count = #hit.jp.method.params, label = advice.label })
        end
      end
    end
  end

  return advised
end

---Calls inside a bean to its own advised methods.
---@param env java-tools.aop.Env
---@return java-tools.aop.Problem[]
local function self_calls(env)
  local out = {}

  for _, entry in ipairs(env.entries) do
    -- In an interface's default methods `this` is the proxy itself, as in Spring Data
    -- repositories, so the calls do go through the advice.
    local advised = entry.type.kind ~= 'interface' and advised_methods(env, entry.type) or {}

    -- Reading the bodies for calls costs a pass over them, so only a class with advised methods gets one.
    if next(advised) then
      for _, call in ipairs(own_calls(env, entry)) do
        for _, a in ipairs(advised[call.name] or {}) do
          if a.count == call.args then
            out[#out + 1] = {
              s = call.s,
              e = call.e,
              severity = severity.WARN,
              code = 'aop.self-invocation',
              message = (
                '%s() is advised by %s, but calling it from inside %s '
                .. "skips the proxy, so the advice doesn't run"
              ):format(call.name, a.label, entry.type.name),
            }

            break
          end
        end
      end
    end
  end

  return out
end

---@param env java-tools.aop.Env
---@return java-tools.aop.Problem[]
function M.problems(env)
  local out = aspects(env)

  for _, advice in ipairs(env.here) do
    if advice.kind == 'Around' then
      vim.list_extend(out, around(env, advice))
    end

    vim.list_extend(out, binding(env, advice))
  end

  vim.list_extend(out, self_calls(env))

  return out
end

return M
