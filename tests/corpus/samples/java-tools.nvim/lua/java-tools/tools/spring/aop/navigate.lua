---@mod java-tools.tools.spring.aop.navigate jumping between pointcuts, advice and methods
---
---@brief [[
---From a named pointcut reference to its @Pointcut method, from an advised method to
---the advice that applies to it, and from an advice to every method it applies to. The
---advised method gets a code lens, and the lens and `:Java aop advised` both end in a
---picker that jumps.
---@brief ]]

local env_mod = require('java-tools.tools.spring.aop.env')
local facts_mod = require('java-tools.tools.spring.aop.facts')
local literals = require('java-tools.java.literals')
local lsputil = require('java-tools.java.lsputil')
local match = require('java-tools.tools.spring.aop.match')
local parser = require('java-tools.tools.spring.aop.pointcut.parser')
local scanner = require('java-tools.java.scanner')
local util = require('java-tools.core.util')

local M = {}

M.COMMAND = 'java-tools.aop.goto'

---@class java-tools.aop.Place
---@field label string
---@field path string
---@field row integer
---@field col integer

---@param jp java-tools.aop.JoinPoint
---@return string
function M.signature(jp)
  local params = vim.tbl_map(function(p)
    return scanner.simple(p.type)
  end, jp.method.params)

  return ('%s.%s(%s)'):format(jp.entry.type.name, jp.method.name, table.concat(params, ', '))
end

---Whether a proxy can intercept the method.
---@param jp java-tools.aop.JoinPoint
---@return boolean
local function interceptable(jp)
  local m = jp.method.modifiers

  return not (m.private or m.static or m.final or jp.entry.type.modifiers.final)
end

---@type table<table, table<table, { advice: java-tools.aop.Advice, maybe: boolean }[]>>
local cache = setmetatable({}, { __mode = 'k' })

---The advice that applies to each method, keyed by the method.
---@param model java-tools.index.Model
---@return table<table, { advice: java-tools.aop.Advice, maybe: boolean }[]>
local function reverse(model)
  if cache[model] then
    return cache[model]
  end

  local by_method = {}
  cache[model] = by_method

  for _, advice in ipairs(facts_mod.of(model).advices) do
    if advice.aspect and advice.kind ~= 'Pointcut' then
      for _, hit in ipairs(match.run(model, advice).hits) do
        if interceptable(hit.jp) then
          local list = by_method[hit.jp.method] or {}
          list[#list + 1] = { advice = advice, maybe = hit.maybe }
          by_method[hit.jp.method] = list
        end
      end
    end
  end

  return by_method
end

---The advice that applies to a method.
---@param model java-tools.index.Model
---@param method java-tools.java.Method
---@return { advice: java-tools.aop.Advice, maybe: boolean }[]
function M.advised_by(model, method)
  return reverse(model)[method] or {}
end

---@param advice java-tools.aop.Advice
---@return java-tools.aop.Place
local function place_of(advice)
  return {
    label = ('%s  (@%s)'):format(advice.label, advice.kind),
    path = advice.entry.path,
    row = advice.method.row,
    col = advice.method.col,
  }
end

---The methods of the buffer that proxies advise, with where each is declared.
---@param env java-tools.aop.Env
---@return { method: java-tools.java.Method, by: { advice: java-tools.aop.Advice, maybe: boolean }[] }[]
function M.advised_methods(env)
  local out = {}

  for _, entry in ipairs(env.entries) do
    for _, m in ipairs(entry.type.methods) do
      local by = M.advised_by(env.model, m)

      if #by > 0 and not m.constructor then
        out[#out + 1] = { method = m, by = by }
      end
    end
  end

  return out
end

---@param ctx java-tools.server.Ctx
---@return lsp.CodeLens[]|nil
function M.code_lens(ctx)
  local env = env_mod.of(ctx)

  if not env then
    return nil
  end

  local out = {}

  for _, item in ipairs(M.advised_methods(env)) do
    local places = vim.tbl_map(function(b)
      return place_of(b.advice)
    end, item.by)

    local title = #places == 1 and ('Advised by ' .. item.by[1].advice.label)
      or ('Advised by %d aspects'):format(#places)
    local pos = lsputil.pos(ctx.lines, item.method.row, item.method.col)

    out[#out + 1] = {
      range = { start = pos, ['end'] = pos },
      command = { title = title, command = M.COMMAND, arguments = { places } },
    }
  end

  return out
end

---Jumps to a place, or asks which when there are several.
---@param places java-tools.aop.Place[]
---@param prompt string
function M.pick(places, prompt)
  if #places == 0 then
    util.notify('Nothing to show')
  elseif #places == 1 then
    util.jump(places[1].path, places[1].row, places[1].col)
  else
    vim.ui.select(places, {
      prompt = prompt,
      format_item = function(p)
        return p.label
      end,
    }, function(p)
      if p then
        util.jump(p.path, p.row, p.col)
      end
    end)
  end
end

---The named pointcut a reference under the cursor points at.
---@param ctx java-tools.server.Ctx
---@return lsp.Location[]|nil
function M.definition(ctx)
  local env = env_mod.of(ctx)
  local pos = env and lsputil.cursor_offset(ctx, ctx.starts)
  local site = env and env_mod.site(env, pos)

  if not site or (site.attr ~= 'value' and site.attr ~= 'pointcut') then
    return nil
  end

  local ast = facts_mod.parse(site.advice)

  if not ast then
    return nil
  end

  local found

  parser.walk(ast, function(node)
    local at = literals.offset(site.strings, pos)

    if node.k == 'ref' and at and at >= node.name_s and at <= node.name_e + 1 then
      found = facts_mod.resolve(env.model, env.facts, site.advice.entry, node.name)
    end
  end)

  if found then
    return { lsputil.location(found.entry.path, found.method.row, found.method.col) }
  end
end

---Every method the advice or pointcut around the cursor applies to.
function M.advised()
  local ctx = require('java-tools.core.server').ctx(vim.uri_from_bufnr(0))
  local env = ctx and env_mod.of(ctx)

  if not env then
    util.notify('The project index is still building')
    return
  end

  local row, col = unpack(vim.api.nvim_win_get_cursor(0))
  local at = ctx.starts[row] + col
  local here

  for _, advice in ipairs(env.here) do
    if at >= advice.ann.s and at <= (advice.method.body_e or advice.method.s) then
      here = advice
    end
  end

  if not here then
    util.notify('No advice here')
    return
  end

  local places = {}

  for _, hit in ipairs(match.run(env.model, here).hits) do
    places[#places + 1] = {
      label = M.signature(hit.jp) .. (hit.maybe and '  (may apply at run time)' or ''),
      path = hit.jp.decl.path,
      row = hit.jp.method.row,
      col = hit.jp.method.col,
    }
  end

  M.pick(places, ('%s applies to'):format(here.label))
end

return M
