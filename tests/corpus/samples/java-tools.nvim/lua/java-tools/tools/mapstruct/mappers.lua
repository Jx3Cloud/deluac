---@mod java-tools.tools.mapstruct.mappers the mappers of a file, read the way the processor reads them
---
---@brief [[
---For every `@Mapper` interface or abstract class in a buffer: its mapping methods with
---their source parameters and target type, the `@Mapping` annotations on each, the
---reporting policy that applies, and the conversions the mapper has at hand, its own,
---those of the mappers in `uses` and of its supertypes.
---
---Anything the index cannot see makes the answer less sure instead of wrong: a source
---type outside the project, a `uses` class that is not there. Checks skip what they
---cannot judge.
---@brief ]]

local literals = require('java-tools.java.literals')
local properties = require('java-tools.java.properties')
local scanner = require('java-tools.java.scanner')
local compat = require('java-tools.tools.mapstruct.compat')

local M = {}

---@class java-tools.mapstruct.Mapping
---@field ann java-tools.java.Annotation
---@field target? string
---@field source? string
---@field target_tokens? java-tools.java.Token[]
---@field source_tokens? java-tools.java.Token[]
---@field ignore boolean
---@field custom boolean A converter is named or an expression computes the value.

---@class java-tools.mapstruct.Source
---@field name string
---@field type string
---@field entry? java-tools.java.TypeEntry
---@field known boolean Every property of it is visible: a project type with known supertypes, or a plain value.

---@class java-tools.mapstruct.Method
---@field node java-tools.java.Method
---@field sources java-tools.mapstruct.Source[]
---@field target java-tools.java.TypeEntry
---@field mappings java-tools.mapstruct.Mapping[]
---@field policy 'ERROR'|'WARN'|'IGNORE'
---@field implicit boolean Properties are mapped by name, nothing is skipped by annotation.
---@field mapper java-tools.mapstruct.Mapper

---@class java-tools.mapstruct.Mapper
---@field type java-tools.java.Type
---@field methods java-tools.mapstruct.Method[]
---@field converters { source: string, target: string }[]
---@field open boolean Some conversion may exist that the index cannot see.
---@field root string Project root.

-- Attributes that name a converter or compute the value, so the types need not match.
local CUSTOM = {
  'expression',
  'constant',
  'qualifiedBy',
  'qualifiedByName',
  'defaultExpression',
  'conditionExpression',
}

-- Methods the processor does not generate a mapping for.
local LIFECYCLE = { 'BeforeMapping', 'AfterMapping', 'ObjectFactory', 'Condition' }

local cache = require('java-tools.core.server').track {} ---@type table<integer, { key: string, values: table }>

---Runs `fn` once per text of the buffer and index state, and gives the same answer after.
---@generic T
---@param ctx java-tools.server.Ctx
---@param slot string
---@param fn fun(): T
---@return T
function M.memo(ctx, slot, fn)
  local key = ctx.tick .. ':' .. require('java-tools.java.index').get(ctx.root).generation
  local hit = cache[ctx.buf]

  if not hit or hit.key ~= key then
    hit = { key = key, values = {} }
    cache[ctx.buf] = hit
  end

  if hit.values[slot] == nil then
    hit.values[slot] = fn()
  end

  return hit.values[slot]
end

---Names of the classes in an annotation argument like `uses = { A.class, B.class }`.
---@param ann java-tools.java.Annotation|nil
---@param key string
---@return string[]
local function classes(ann, key)
  local v = ann and ann.args[key]
  local out = {}

  for _, item in ipairs(v and (v.kind == 'array' and v.value or { v }) or {}) do
    local name = item.kind == 'expr' and item.value:match('^([%w_.$]+)%.class$')

    if name then
      out[#out + 1] = name
    end
  end

  return out
end

---The `@Mapping` annotations of a method, those inside `@Mappings` too.
---@param node java-tools.java.Method
---@return java-tools.java.Annotation[]
local function mapping_annotations(node)
  local out = {}

  for _, a in ipairs(node.annotations) do
    if a.name == 'Mapping' then
      out[#out + 1] = a
    elseif a.name == 'Mappings' and a.args.value then
      local v = a.args.value

      for _, item in ipairs(v.kind == 'array' and v.value or { v }) do
        if item.kind == 'annotation' then
          out[#out + 1] = item.value
        end
      end
    end
  end

  return out
end

---@param ann java-tools.java.Annotation
---@return java-tools.mapstruct.Mapping
local function mapping(ann)
  local custom = false

  for _, key in ipairs(CUSTOM) do
    custom = custom or ann.args[key] ~= nil
  end

  return {
    ann = ann,
    target = scanner.arg_string(ann, 'target'),
    source = scanner.arg_string(ann, 'source'),
    target_tokens = literals.attribute(ann, 'target')[1],
    source_tokens = literals.attribute(ann, 'source')[1],
    ignore = scanner.arg_text(ann, 'ignore') == 'true',
    custom = custom,
  }
end

---The reporting policy: the method's `@BeanMapping`, then the mapper, its config, the
---compiler argument of the build, and WARN.
---@param root string
---@param bean java-tools.java.Annotation|nil
---@param mapper java-tools.java.Annotation
---@param config java-tools.java.Annotation|nil
---@return 'ERROR'|'WARN'|'IGNORE'
local function policy(root, bean, mapper, config)
  -- `false` keeps the list whole when there is no `@BeanMapping` or config.
  for _, ann in ipairs { bean or false, mapper, config or false } do
    local set = ann and (scanner.arg_text(ann, 'unmappedTargetPolicy') or ''):match('(%u+)$')

    if set then
      return set
    end
  end

  local build = require('java-tools.core.project').get(root).text:match('Amapstruct%.unmappedTargetPolicy=(%u+)')

  return build or 'WARN'
end

---The single value parameter of a method that converts, like `Money map(String value)`.
---@param node java-tools.java.Method
---@return string|nil
local function converts(node)
  local only

  for _, p in ipairs(node.params) do
    if not scanner.find_any(p.annotations, { 'MappingTarget', 'Context', 'TargetType' }) then
      if only then
        return nil
      end

      only = p.type
    end
  end

  return node.type ~= 'void' and only or nil
end

---Whether a type could stand for anything: `Object` or a type variable.
---@param ty string
---@return boolean
local function vague(ty)
  return ty == 'Object' or ty:match('^%u$') ~= nil
end

---Conversions a mapper has: methods of its own, its supertypes, the `uses` mappers and
---those of its `@MapperConfig`.
---@param model java-tools.index.Model
---@param entry java-tools.java.TypeEntry
---@param ann java-tools.java.Annotation
---@param config? java-tools.java.TypeEntry
---@return { source: string, target: string }[] converters, boolean open
local function converters(model, entry, ann, config)
  local out, open = {}, false
  local entries = { entry }
  local names = classes(ann, 'uses')

  if config then
    vim.list_extend(names, classes(scanner.find(config.type.annotations, 'MapperConfig'), 'uses'))
  end

  for _, name in ipairs(names) do
    local used = properties.resolve(model, name, entry.file)

    if used then
      entries[#entries + 1] = used
    else
      open = true
    end
  end

  for _, e in ipairs(entries) do
    local chain, complete = properties.chain(model, e)
    open = open or not complete

    for _, c in ipairs(chain) do
      for _, m in ipairs(c.type.methods) do
        local source = not m.constructor and not m.modifiers.private and converts(m)

        if source then
          out[#out + 1] = { source = compat.normalize(source), target = compat.normalize(m.type) }
          open = open or vague(m.type) or vague(source)
        end
      end
    end
  end

  return out, open
end

---@param model java-tools.index.Model
---@param entry java-tools.java.TypeEntry
---@param p { name: string, type: string }
---@return java-tools.mapstruct.Source
local function source_of(model, entry, p)
  local found = properties.resolve(model, p.type, entry.file)
  local complete = true

  if found then
    complete = select(2, properties.chain(model, found))
  end

  return {
    name = p.name,
    type = p.type,
    entry = found,
    known = found ~= nil and complete or compat.kind(model, p.type, entry.path) == 'scalar',
  }
end

---The mapping method the processor generates for `node`, or nil when it generates none.
---@param model java-tools.index.Model
---@param mapper java-tools.mapstruct.Mapper
---@param entry java-tools.java.TypeEntry
---@param node java-tools.java.Method
---@return java-tools.mapstruct.Method|nil
local function method(model, mapper, entry, node)
  local mods = node.modifiers
  local generated = entry.type.kind == 'interface' and not (mods.default or mods.static or mods.private)
    or entry.type.kind == 'class' and mods.abstract

  local bean = scanner.find(node.annotations, 'BeanMapping')

  if node.constructor or not generated or scanner.find_any(node.annotations, LIFECYCLE) then
    return nil
  elseif bean and bean.args.resultType then
    return nil
  end

  local sources, target_type = {}, node.type ~= 'void' and node.type or nil

  for _, p in ipairs(node.params) do
    if scanner.find(p.annotations, 'MappingTarget') then
      target_type = p.type
    elseif not scanner.find_any(p.annotations, { 'Context', 'TargetType' }) then
      sources[#sources + 1] = source_of(model, entry, p)
    end
  end

  local target = target_type and properties.resolve(model, target_type, entry.file)

  if #sources == 0 or not target or target.type.kind == 'enum' or target.type.kind == 'interface' then
    return nil
  end

  local ann = scanner.find(entry.type.annotations, 'Mapper')
  local config = properties.resolve(model, classes(ann, 'config')[1] or '', entry.file)

  return {
    node = node,
    sources = sources,
    target = target,
    mappings = vim.tbl_map(mapping, mapping_annotations(node)),
    policy = policy(mapper.root, bean, ann, config and scanner.find(config.type.annotations, 'MapperConfig')),
    implicit = not scanner.find_any(node.annotations, { 'InheritConfiguration', 'InheritInverseConfiguration' })
      and not (bean and scanner.arg_text(bean, 'ignoreByDefault') == 'true'),
    mapper = mapper,
  }
end

---The mappers declared in the buffer.
---@param ctx java-tools.server.Ctx
---@return java-tools.mapstruct.Mapper[]
function M.of(ctx)
  return M.memo(ctx, 'mappers', function()
    local model = require('java-tools.java.index').model(ctx.root)
    local out = {}

    for _, t in ipairs(ctx.scan.all_types) do
      local ann = scanner.find(t.annotations, 'Mapper')

      if ann and (t.kind == 'interface' or t.kind == 'class') then
        local entry = { type = t, file = ctx.scan, path = ctx.path }
        local config = properties.resolve(model, classes(ann, 'config')[1] or '', ctx.scan)
        local mapper = { type = t, methods = {}, root = ctx.root }
        mapper.converters, mapper.open = converters(model, entry, ann, config)

        for _, node in ipairs(t.methods) do
          mapper.methods[#mapper.methods + 1] = method(model, mapper, entry, node)
        end

        out[#out + 1] = mapper
      end
    end

    return out
  end)
end

---The mapping method that has `node`, or nil.
---@param mappers java-tools.mapstruct.Mapper[]
---@param node java-tools.java.Method
---@return java-tools.mapstruct.Method|nil
function M.method_of(mappers, node)
  for _, mapper in ipairs(mappers) do
    for _, m in ipairs(mapper.methods) do
      if m.node == node then
        return m
      end
    end
  end
end

return M
