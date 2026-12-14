---@mod java-tools.tools.spring.aop.complete completion inside pointcuts
---
---@brief [[
---Completes where a pointcut is written: the designators and named pointcuts at the
---start of a term, packages, types and methods of the project in a type position,
---annotation types where an annotation designator takes one, the advice's parameter
---names where a designator can bind one, and the `returning`, `throwing` and
---`argNames` values.
---@brief ]]

local env_mod = require('java-tools.tools.spring.aop.env')
local lexer = require('java-tools.tools.spring.aop.pointcut.lexer')
local literals = require('java-tools.java.literals')
local lsputil = require('java-tools.java.lsputil')
local parser = require('java-tools.tools.spring.aop.pointcut.parser')
local scanner = require('java-tools.java.scanner')
local types = require('java-tools.tools.spring.aop.types')

local M = {}

local kinds = vim.lsp.protocol.CompletionItemKind

local MODIFIERS = { 'public', 'protected', 'private', 'static', 'final' }

local DOCS = {
  execution = 'Matches the execution of methods: `execution(modifiers? return declaring-type? name(params) throws?)`.',
  within = 'Matches methods of the types in a package or a type.',
  this = 'The proxy is an instance of the type, or the bound name.',
  target = 'The bean behind the proxy is an instance of the type, or the bound name.',
  args = 'The arguments are instances of these types at run time.',
  ['@annotation'] = 'The method has the annotation.',
  ['@within'] = 'The declaring class has the annotation.',
  ['@target'] = 'The bean class has the annotation.',
  ['@args'] = 'The run time types of the arguments have the annotations.',
  bean = 'Matches the bean with this name. `*` works as a wildcard.',
}

-- Annotations people point at, by the namespace they live in. `~` is javax or jakarta.
local KNOWN_ANNOTATIONS = {
  'org.springframework.transaction.annotation.Transactional',
  '~.transaction.Transactional',
  'org.springframework.cache.annotation.Cacheable',
  'org.springframework.cache.annotation.CacheEvict',
  'org.springframework.cache.annotation.CachePut',
  'org.springframework.scheduling.annotation.Async',
  'org.springframework.scheduling.annotation.Scheduled',
  'org.springframework.context.event.EventListener',
  'org.springframework.security.access.prepost.PreAuthorize',
  'org.springframework.web.bind.annotation.GetMapping',
  'org.springframework.web.bind.annotation.PostMapping',
  'org.springframework.web.bind.annotation.RequestMapping',
  'org.springframework.validation.annotation.Validated',
}

local ANNOTATION_DESIGNATORS = { ['@annotation'] = true, ['@within'] = true, ['@target'] = true, ['@args'] = true }
local TYPE_DESIGNATORS = { within = true, this = true, target = true, args = true, execution = true }
local BINDING_DESIGNATORS = {
  this = true,
  target = true,
  args = true,
  ['@annotation'] = true,
  ['@target'] = true,
  ['@within'] = true,
  ['@args'] = true,
}

---Where the cursor is in an expression: the designator it's inside, and the word it ends.
---@param before string
---@return string|nil designator, string prefix, integer start, java-tools.aop.Token[] inner Tokens since the
---designator's parenthesis.
local function context(before)
  local toks = lexer.lex(before)
  local last = toks[#toks]
  local prefix, start = '', #before + 1

  if last and last.k == 'word' and last.e == #before then
    prefix, start = last.v, last.s
    toks[#toks] = nil
  end

  local stack = {}

  for i, t in ipairs(toks) do
    if t.k == '(' then
      local name = toks[i - 1]
      stack[#stack + 1] = { name = name and name.v, at = i }
    elseif t.k == ')' then
      stack[#stack] = nil
    end
  end

  for i = #stack, 1, -1 do
    if vim.list_contains(parser.DESIGNATORS, stack[i].name) then
      return stack[i].name, prefix, start, vim.list_slice(toks, stack[i].at + 1)
    end
  end

  return nil, prefix, start, toks
end

---Names of the advice's parameters a designator can bind.
---@param advice java-tools.aop.Advice
---@return string[]
local function advice_params(advice)
  local out = {}

  for _, p in ipairs(advice.method.params) do
    local t = scanner.simple(p.type)

    if t ~= 'JoinPoint' and t ~= 'ProceedingJoinPoint' and t ~= 'StaticPart' then
      out[#out + 1] = p.name
    end
  end

  return out
end

---Packages and types one step under `prefix`, or the methods of the class it names.
---@param env java-tools.aop.Env
---@param prefix string
---@return { label: string, kind: integer, insert?: string, detail?: string }[]
local function type_items(env, prefix)
  local out, seen = {}, {}
  local base, rest = prefix:match('^(.*)%.([^.]*)$')

  local function add(item)
    if not seen[item.label] then
      seen[item.label] = true
      out[#out + 1] = item
    end
  end

  if base then
    local class = types.entry(env.model, base)

    for _, m in ipairs(class and class.type.methods or {}) do
      if not m.constructor then
        add { label = m.name, kind = kinds.Method, detail = class.type.name }
      end
    end

    for _, list in pairs(env.model.types) do
      for _, e in ipairs(list) do
        local q = e.type.qualified
        local next_part = vim.startswith(q, base .. '.') and q:sub(#base + 2):match('^[^.]+')

        if next_part and vim.startswith(next_part, rest) then
          local is_type = q == base .. '.' .. next_part
          add { label = next_part, kind = is_type and kinds.Class or kinds.Module, detail = is_type and q or nil }
        end
      end
    end

    return out
  end

  for _, list in pairs(env.model.types) do
    for _, e in ipairs(list) do
      local q = e.type.qualified
      add { label = e.type.name, kind = kinds.Class, detail = q, insert = q }
      add { label = q:match('^[^.]+'), kind = kinds.Module, insert = q:match('^[^.]+') }
    end
  end

  return out
end

---@param env java-tools.aop.Env
---@return { label: string, kind: integer, insert?: string, detail?: string }[]
local function annotation_items(env)
  local out = {}
  local jakarta = require('java-tools.core.project').get(env.ctx.root).versions.jakarta == true

  for _, list in pairs(env.model.types) do
    for _, e in ipairs(list) do
      if e.type.kind == 'annotation' then
        out[#out + 1] =
          { label = e.type.name, kind = kinds.Class, detail = e.type.qualified, insert = e.type.qualified }
      end
    end
  end

  for _, name in ipairs(KNOWN_ANNOTATIONS) do
    local q = name:gsub('^~', jakarta and 'jakarta' or 'javax')
    out[#out + 1] = { label = q:match('([^.]+)$'), kind = kinds.Class, detail = q, insert = q }
  end

  return out
end

---Named pointcuts the class can refer to.
---@param env java-tools.aop.Env
---@param advice java-tools.aop.Advice
---@return { label: string, kind: integer, insert: string, detail: string }[]
local function pointcut_items(env, advice)
  local out = {}

  for _, a in ipairs(types.ancestors(env.model, advice.entry).list) do
    for name, pc in pairs(a.entry and env.facts.pointcuts[a.entry.type] or {}) do
      local params = vim.tbl_map(function(p)
        return p.name
      end, pc.method.params)

      out[#out + 1] = {
        label = name .. '()',
        kind = kinds.Function,
        insert = ('%s(%s)'):format(name, table.concat(params, ', ')),
        detail = pc.label,
        doc = pc.text and ('`' .. pc.text .. '`') or nil,
      }
    end
  end

  for _, pc in ipairs(env.facts.advices) do
    if pc.kind == 'Pointcut' and pc.entry ~= advice.entry then
      out[#out + 1] = {
        label = pc.label .. '()',
        kind = kinds.Function,
        insert = ('%s.%s()'):format(pc.entry.type.qualified, pc.method.name),
        detail = pc.text,
      }
    end
  end

  return out
end

---Items for the inside of a pointcut string.
---@param env java-tools.aop.Env
---@param site java-tools.aop.Site
---@param before string
---@return { label: string, kind?: integer, insert?: string, detail?: string, doc?: string }[], integer start
local function expression_items(env, site, before)
  local designator, prefix, start, inner = context(before)
  local out = {}

  if designator then
    if designator == 'bean' then
      for _, b in ipairs(require('java-tools.tools.spring.beans.graph').of(env.model).beans) do
        out[#out + 1] = { label = b.name, kind = kinds.Value, detail = b.type }
      end

      return out, start
    end

    if BINDING_DESIGNATORS[designator] then
      for _, name in ipairs(advice_params(site.advice)) do
        out[#out + 1] = { label = name, kind = kinds.Variable, detail = 'bound parameter' }
      end
    end

    if ANNOTATION_DESIGNATORS[designator] then
      vim.list_extend(out, annotation_items(env))
    elseif TYPE_DESIGNATORS[designator] then
      if designator == 'execution' and #inner == 0 then
        for _, m in ipairs(MODIFIERS) do
          out[#out + 1] = { label = m, kind = kinds.Keyword }
        end

        out[#out + 1] = { label = '*', kind = kinds.Keyword }
      end

      vim.list_extend(out, type_items(env, prefix))

      if designator == 'args' then
        out[#out + 1] = { label = '..', kind = kinds.Keyword, detail = 'any parameters' }
      end
    end

    return out, start
  end

  for _, d in ipairs(parser.DESIGNATORS) do
    out[#out + 1] = { label = d, kind = kinds.Keyword, insert = d .. '(', doc = DOCS[d] }
  end

  vim.list_extend(out, pointcut_items(env, site.advice))

  return out, start
end

---@param ctx java-tools.server.Ctx
---@return lsp.CompletionItem[]|nil
function M.completion(ctx)
  local env = env_mod.of(ctx)

  if not env then
    return nil
  end

  local starts = ctx.starts
  local pos = lsputil.cursor_offset(ctx, starts)
  local site = env_mod.site(env, pos)

  if not site then
    return nil
  end

  local text = literals.text(site.strings)
  local before = text:sub(1, site.off - 1)
  local items, start

  if site.attr == 'returning' or site.attr == 'throwing' or site.attr == 'argNames' then
    local word = before:match('[%w_$]*$')
    start = #before - #word + 1
    items = vim.tbl_map(function(name)
      return { label = name, kind = kinds.Variable }
    end, advice_params(site.advice))
  else
    items, start = expression_items(env, site, before)
  end

  local range = lsputil.range(starts, ctx.lines, literals.to_buffer(site.strings, start), pos)

  return vim.tbl_map(function(it)
    return lsputil.item(it, range)
  end, items)
end

return M
