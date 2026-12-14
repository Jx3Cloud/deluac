---@mod java-tools.tools.spring.aop.env the aspects of one buffer
---
---@brief [[
---Gathers what the features need to answer for a Java buffer: the project model, the
---advice and pointcuts in the file, and which pointcut string the cursor is in. It
---gives nothing until the project index is built, so nothing waits on it.
---@brief ]]

local facts_mod = require('java-tools.tools.spring.aop.facts')
local literals = require('java-tools.java.literals')
local types = require('java-tools.tools.spring.aop.types')

local M = {}

---@class java-tools.aop.Env
---@field ctx java-tools.server.Ctx
---@field model java-tools.index.Model
---@field facts java-tools.aop.Facts
---@field file java-tools.java.File
---@field here java-tools.aop.Advice[] Advice and pointcuts written in the buffer.
---@field entries java-tools.aop.Entry[] Classes of the buffer.

---@class java-tools.aop.Site
---@field advice java-tools.aop.Advice
---@field attr string
---@field strings java-tools.java.Token[]
---@field off integer Cursor offset in the string's text.

---@param ctx java-tools.server.Ctx
---@return java-tools.aop.Env|nil
function M.of(ctx)
  local index = require('java-tools.java.index')

  if not index.is_built(ctx.root) then
    index.get(ctx.root)
    return nil
  end

  local file = index.file(ctx.path)

  if not file then
    return nil
  end

  local model = index.model(ctx.root)
  local facts = facts_mod.of(model)
  local env = { ctx = ctx, model = model, facts = facts, file = file, here = {}, entries = {} }

  for _, t in ipairs(file.all_types) do
    local entry = types.entry(model, t.qualified)

    if entry and entry.type == t then
      table.insert(env.entries, entry)
    end
  end

  for _, advice in ipairs(facts.advices) do
    if advice.entry.file == file then
      table.insert(env.here, advice)
    end
  end

  return env
end

---The pointcut string, or `returning`, `throwing` or `argNames` value, around a buffer offset.
---@param env java-tools.aop.Env
---@param pos integer 1-based buffer offset.
---@return java-tools.aop.Site|nil
function M.site(env, pos)
  local attrs = { 'value', 'pointcut', 'returning', 'throwing', 'argNames' }

  for _, advice in ipairs(env.here) do
    if pos >= advice.ann.s and pos <= advice.ann.e + 1 then
      for _, attr in ipairs(attrs) do
        for _, strings in ipairs(literals.attribute(advice.ann, attr)) do
          local off = literals.offset(strings, pos)

          if off then
            return { advice = advice, attr = attr, strings = strings, off = off }
          end
        end
      end
    end
  end
end

return M
