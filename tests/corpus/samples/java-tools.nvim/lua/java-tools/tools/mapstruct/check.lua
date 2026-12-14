---@mod java-tools.tools.mapstruct.check what the processor would report, found while editing
---
---@brief [[
---The checks MapStruct only runs at build time, for each mapping method of a mapper:
---
---  - target properties nothing maps, by the reporting policy that applies
---  - `@Mapping` targets and sources that name no property, resolved through nested types
---  - a source of a method with several sources that no parameter qualifies, and a
---    property name that several sources share
---  - property types the processor cannot convert and no method of the mapper covers
---
---Each problem carries what a fix needs: where the name is and what it could be.
---@brief ]]

local literals = require('java-tools.java.literals')
local lsputil = require('java-tools.java.lsputil')
local mappers = require('java-tools.tools.mapstruct.mappers')
local names = require('java-tools.tools.mapstruct.names')
local paths = require('java-tools.tools.mapstruct.paths')
local properties = require('java-tools.java.properties')
local compat = require('java-tools.tools.mapstruct.compat')

local M = {}

local ERROR, WARN = vim.diagnostic.severity.ERROR, vim.diagnostic.severity.WARN

---@class java-tools.mapstruct.Problem
---@field range lsp.Range
---@field severity integer
---@field message string
---@field code string
---@field method java-tools.mapstruct.Method
---@field mapping? java-tools.mapstruct.Mapping
---@field unmapped? java-tools.java.Property[] The target properties nothing maps.
---@field rename? { range: lsp.Range, to: string[] } Texts that could replace the name in the range.
---@field choices? { name: string, source: string }[] Sources a shared property name may come from.
---@field property? string The target property of an ambiguous name.
---@field continues? boolean The processor goes on to report unmapped properties after it.

---@param ctx java-tools.server.Ctx
---@param node java-tools.java.Method
---@return lsp.Range
local function method_range(ctx, node)
  return lsputil.range(ctx.starts, ctx.lines, node.s, node.s + #node.name)
end

---The range of the segment `index` of a path written in string tokens.
---@param ctx java-tools.server.Ctx
---@param tokens java-tools.java.Token[]
---@param from integer First segment of the range.
---@param to? integer Last segment, `from` by default.
---@return lsp.Range
local function segment_range(ctx, tokens, from, to)
  local segs = paths.segments(literals.text(tokens))
  local last = segs[to or from]

  local s = literals.to_buffer(tokens, segs[from].at)
  local e = literals.to_buffer(tokens, last.at + #last.name)

  return lsputil.range(ctx.starts, ctx.lines, s, e)
end

---The path with segment `index` replaced, as the processor suggests it.
---@param path string
---@param index integer
---@param name string
---@return string
local function with_segment(path, index, name)
  local parts = vim.split(path, '.', { plain = true })
  parts[index] = name

  return table.concat(parts, '.', 1, index)
end

---The sentence the processor adds when a name is close to an existing one.
---@param guess string|nil
---@return string
local function hint(guess)
  return guess and (' Did you mean "%s"?'):format(guess) or ''
end

---@param ctx java-tools.server.Ctx
---@param m java-tools.mapstruct.Method
---@param mapping java-tools.mapstruct.Mapping
---@param walk java-tools.mapstruct.Walk
---@param out java-tools.mapstruct.Problem[]
local function target_problem(ctx, m, mapping, walk, out)
  local err, tokens = walk.error, mapping.target_tokens
  local problem = { severity = ERROR, method = m, mapping = mapping, code = 'mapstruct.target' }

  if err then
    local written = paths.segments(mapping.target)[err.index].name
    local close = names.closest(written, err.candidates)
    problem.range = segment_range(ctx, tokens, err.index)
    problem.rename = { range = problem.range, to = close and { close } or {} }
    problem.continues = err.index > 1

    if err.index == 1 then
      problem.message = ('Unknown property "%s" in result type %s.%s'):format(written, err.type, hint(close))
    else
      problem.message = ('Unknown property "%s" in type %s for target name "%s".%s'):format(
        written,
        err.type,
        mapping.target,
        hint(close and with_segment(mapping.target, err.index, close))
      )
    end
  elseif walk.readonly and not mapping.ignore then
    problem.range = segment_range(ctx, tokens, 1, #walk.props)
    problem.message = ('Property "%s" has no write accessor in %s.'):format(mapping.target, m.target.type.name)
  else
    return
  end

  out[#out + 1] = problem
end

---@param ctx java-tools.server.Ctx
---@param m java-tools.mapstruct.Method
---@param mapping java-tools.mapstruct.Mapping
---@param walk java-tools.mapstruct.Walk
---@param out java-tools.mapstruct.Problem[]
local function source_problem(ctx, m, mapping, walk, out)
  local err, tokens = walk.error, mapping.source_tokens
  local segs = paths.segments(mapping.source)
  local problem = { severity = ERROR, method = m, mapping = mapping, code = 'mapstruct.source' }
  local name = segs[err.index].name

  problem.range = segment_range(ctx, tokens, err.index)

  if err.kind == 'param' then
    problem.message = ('Method has no source parameter named "%s". Method source parameters are: "%s".'):format(
      name,
      table.concat(err.candidates, ', ')
    )
    problem.rename = { range = problem.range, to = {} }

    -- Only a parameter that has the property is worth offering.
    local model = require('java-tools.java.index').model(ctx.root)

    for _, s in ipairs(m.sources) do
      if s.entry and properties.find(properties.read(model, s.entry), name) then
        table.insert(problem.rename.to, s.name .. '.' .. name)
      end
    end
  else
    local close = names.closest(name, err.candidates)
    problem.message = ('No property named "%s" exists in source parameter(s).%s'):format(
      mapping.source:sub(1, segs[err.index].at + #name - 1),
      hint(close and with_segment(mapping.source, err.index, close))
    )
    problem.rename = { range = problem.range, to = close and { close } or {} }
  end

  out[#out + 1] = problem
end

---A type the way the processor prints it: no packages, no spaces.
---@param ty string
---@return string
local function printed(ty)
  return (compat.normalize(ty):gsub('[%w_$]+%.', ''))
end

---The message the processor gives for a property it cannot convert.
---@param from string
---@param from_name string
---@param to string
---@param to_name string
---@return string
local function mismatch_message(from, from_name, to, to_name)
  from, to = printed(from), printed(to)

  local text = 'Can\'t map property "%s %s" to "%s %s". '
    .. 'Consider to declare/implement a mapping method: "%s map(%s value)".'

  return text:format(from, from_name, to, to_name, to, from)
end

---Whether a mapping gives a property a value the processor cannot convert.
---@param model java-tools.index.Model
---@param m java-tools.mapstruct.Method
---@param mapping java-tools.mapstruct.Mapping
---@param source java-tools.mapstruct.Walk|nil
---@param target java-tools.mapstruct.Walk
---@return boolean
local function mismatched(model, m, mapping, source, target)
  if not source or mapping.custom or mapping.ignore then
    return false
  end

  if source.error or source.unknown or target.error or target.unknown then
    return false
  end

  local from, to = source.props[#source.props], target.props[#target.props]

  return from ~= nil and to ~= nil and compat.unconvertible(model, m.mapper, from, to)
end

---Checks the written `@Mapping` annotations of a method.
---@param ctx java-tools.server.Ctx
---@param model java-tools.index.Model
---@param m java-tools.mapstruct.Method
---@param out java-tools.mapstruct.Problem[]
---@return table<string, boolean> covered, boolean unsure
local function explicit(ctx, model, m, out)
  local covered, unsure = {}, false

  for _, mapping in ipairs(m.mappings) do
    local source = mapping.source and mapping.source_tokens and paths.source(model, m, mapping.source)

    if source and source.error then
      source_problem(ctx, m, mapping, source, out)
    end

    if mapping.target == '.' then
      -- A whole source is spread over the target, so its properties are mapped.
      local spread = source and not source.error and source.type and properties.resolve(model, source.type, ctx.scan)

      for _, p in ipairs(spread and properties.read(model, spread) or {}) do
        covered[p.name] = true
      end

      unsure = unsure or not spread
    elseif mapping.target and mapping.target_tokens then
      covered[mapping.target:match('^[^.]*')] = true

      local target = paths.target(model, m, mapping.target)
      target_problem(ctx, m, mapping, target, out)

      if mismatched(model, m, mapping, source, target) then
        out[#out + 1] = {
          range = segment_range(ctx, mapping.source_tokens, 1, #paths.segments(mapping.source)),
          severity = ERROR,
          message = mismatch_message(source.type, mapping.source, target.type, mapping.target),
          code = 'mapstruct.convert',
          method = m,
          mapping = mapping,
        }
      end
    end
  end

  return covered, unsure
end

---Checks what is mapped by name: each target property a source can fill.
---@param ctx java-tools.server.Ctx
---@param model java-tools.index.Model
---@param m java-tools.mapstruct.Method
---@param covered table<string, boolean>
---@param unsure boolean
---@param out java-tools.mapstruct.Problem[]
local function implicit(ctx, model, m, covered, unsure, out)
  local reads, known = {}, true

  for i, s in ipairs(m.sources) do
    reads[i] = s.entry and properties.read(model, s.entry) or {}
    known = known and s.known
  end

  local unmapped = {}

  for _, t in ipairs(properties.write(model, m.target)) do
    if not covered[t.name] then
      local found = {}

      for i, s in ipairs(m.sources) do
        local p = properties.find(reads[i], t.name)

        if p then
          found[#found + 1] = { source = s, prop = p }
        end
      end

      local direct = vim.tbl_filter(function(s)
        return s.name == t.name
      end, m.sources)

      if #found > 1 then
        out[#out + 1] = {
          range = method_range(ctx, m.node),
          severity = ERROR,
          message = ('Several possible source properties for target property "%s".'):format(t.name),
          code = 'mapstruct.ambiguous',
          method = m,
          property = t.name,
          choices = vim.tbl_map(function(f)
            return { name = f.source.name, source = f.source.name .. '.' .. t.name }
          end, found),
        }
      elseif #found == 0 and #direct == 0 then
        unmapped[#unmapped + 1] = t
      elseif #found == 1 and compat.unconvertible(model, m.mapper, found[1].prop, t) then
        out[#out + 1] = {
          range = method_range(ctx, m.node),
          severity = ERROR,
          message = mismatch_message(found[1].prop.type, t.name, t.type, t.name),
          code = 'mapstruct.convert',
          method = m,
        }
      end
    end
  end

  if #unmapped > 0 and known and not unsure and m.policy ~= 'IGNORE' then
    local list = vim.tbl_map(function(p)
      return p.name
    end, unmapped)
    local noun = #list == 1 and 'property' or 'properties'

    out[#out + 1] = {
      range = method_range(ctx, m.node),
      severity = m.policy == 'ERROR' and ERROR or WARN,
      message = ('Unmapped target %s: "%s".'):format(noun, table.concat(list, ', ')),
      code = 'mapstruct.unmapped',
      method = m,
      unmapped = unmapped,
    }
  end
end

---Everything wrong with the mappers of the buffer.
---@param ctx java-tools.server.Ctx
---@return java-tools.mapstruct.Problem[]
function M.of(ctx)
  return mappers.memo(ctx, 'problems', function()
    local model = require('java-tools.java.index').model(ctx.root)
    local out = {}

    for _, mapper in ipairs(mappers.of(ctx)) do
      for _, m in ipairs(mapper.methods) do
        local before = #out
        local covered, unsure = explicit(ctx, model, m, out)

        -- The processor gives up on a method with most wrong mappings before it looks at the rest.
        local stopped = vim.iter(vim.list_slice(out, before + 1)):any(function(p)
          return not p.continues
        end)

        if m.implicit and not stopped then
          implicit(ctx, model, m, covered, unsure, out)
        end
      end
    end

    return out
  end)
end

return M
