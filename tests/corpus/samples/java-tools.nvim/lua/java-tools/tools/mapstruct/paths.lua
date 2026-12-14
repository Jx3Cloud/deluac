---@mod java-tools.tools.mapstruct.paths property paths of @Mapping
---
---@brief [[
---Follows `address.street` through the types, the way the processor does for the
---`source` and `target` of a `@Mapping`: a source starts at a source parameter's
---property (or at the parameter, which a method with several sources requires), a target
---at a property of the result type. Types outside the project end the walk with no
---verdict, since nothing can be said about what they hold.
---@brief ]]

local properties = require('java-tools.java.properties')

local M = {}

---@class java-tools.mapstruct.Walk
---@field props java-tools.java.Property[] One for each segment that was resolved.
---@field type? string Type the path ends at, when it is known.
---@field source? java-tools.mapstruct.Source The source parameter a source path starts at.
---@field readonly? boolean A target that only has a getter.
---@field unknown? boolean The walk reached a type the index cannot see.
---@field error? { index: integer, kind: 'param'|'property', candidates: string[], type: string }

---Splits a path into segments, with the start offset of each in the path.
---@param text string
---@return { name: string, at: integer }[]
function M.segments(text)
  local out, at = {}, 1

  for name in (text .. '.'):gmatch('([^.]*)%.') do
    out[#out + 1] = { name = name, at = at }
    at = at + #name + 1
  end

  return out
end

---@param list java-tools.java.Property[]
---@return string[]
local function names(list)
  return vim.tbl_map(function(p)
    return p.name
  end, list)
end

---Walks `segments` through the properties `list_of` gives for each type.
---@param model java-tools.index.Model
---@param entry java-tools.java.TypeEntry|nil
---@param ty string
---@param segments { name: string }[]
---@param first integer Index of the first segment, for errors.
---@param list_of fun(entry: java-tools.java.TypeEntry): java-tools.java.Property[]
---@return java-tools.mapstruct.Walk
local function walk(model, entry, ty, segments, first, list_of)
  local result = { props = {}, type = ty }

  for i, seg in ipairs(segments) do
    if not entry then
      return { props = result.props, unknown = true }
    end

    local list = list_of(entry)
    local p = properties.find(list, seg.name)

    if not p then
      if select(2, properties.chain(model, entry)) then
        local err = { index = first + i - 1, kind = 'property', candidates = names(list), type = entry.type.name }

        return { props = result.props, error = err }
      end

      return { props = result.props, unknown = true }
    end

    result.props[#result.props + 1] = p
    result.type = p.type
    entry = properties.resolve(model, p.type, model.files[p.path])
  end

  return result
end

---Resolves a source path of a method.
---@param model java-tools.index.Model
---@param m java-tools.mapstruct.Method
---@param path string
---@return java-tools.mapstruct.Walk
function M.source(model, m, path)
  local segments = M.segments(path)
  local param

  if #m.sources > 1 then
    for _, s in ipairs(m.sources) do
      param = param or (s.name == segments[1].name and s or nil)
    end

    if not param then
      return {
        props = {},
        error = {
          index = 1,
          kind = 'param',
          candidates = vim.tbl_map(function(s)
            return s.name
          end, m.sources),
          type = '',
        },
      }
    end

    table.remove(segments, 1)
  else
    param = m.sources[1]

    -- `person.name` and `name` both read the property of the only source.
    local own = param.entry and properties.find(properties.read(model, param.entry), param.name)

    if segments[1].name == param.name and not own then
      table.remove(segments, 1)
    end
  end

  local result = walk(model, param.entry, param.type, segments, 1, function(e)
    return properties.read(model, e)
  end)

  result.source = param

  return result
end

---Resolves a target path of a method. A path ending at a property with only a getter is
---flagged `readonly`, which a mapping may ignore but not fill.
---@param model java-tools.index.Model
---@param m java-tools.mapstruct.Method
---@param path string
---@return java-tools.mapstruct.Walk
function M.target(model, m, path)
  local result = walk(model, m.target, m.target.type.name, M.segments(path), 1, function(e)
    local list = properties.write(model, e)

    for _, p in ipairs(properties.read(model, e)) do
      if not properties.find(list, p.name) then
        list[#list + 1] = vim.tbl_extend('force', p, { readonly = true })
      end
    end

    return list
  end)

  result.readonly = #result.props > 0 and result.props[#result.props].readonly or nil

  return result
end

return M
