---@mod java-tools.tools.mapstruct.new write a mapper between two types
---
---@brief [[
---`:Java mapstruct new` asks for a source type, then for the target: a type of the project
---or a new DTO made from the fields of the source, a record on Java 16 and later. Projects
---with MapStruct get a `@Mapper` interface. Projects without it get a hand-written mapper,
---in the style Java developers write today, with the Java version of the build deciding
---between records, `toList()` and `Collectors.toList()`.
---
---Options: the way back (`toEntity`), list variants, an update method, and for a new
---record in a project without MapStruct a static `from` factory on the record itself.
---@brief ]]

local dto = require('java-tools.tools.mapstruct.dto')
local names = require('java-tools.tools.mapstruct.names')
local plan = require('java-tools.tools.mapstruct.plan')
local properties = require('java-tools.java.properties')
local scanner = require('java-tools.java.scanner')
local util = require('java-tools.core.util')

local M = {}

---@class java-tools.mapstruct.Opts
---@field model java-tools.index.Model
---@field source java-tools.java.TypeEntry
---@field target? java-tools.java.TypeEntry An existing target. A new DTO is made from `dto` when absent.
---@field dto? { name: string, fields: java-tools.java.Property[] }
---@field name? string Name of the mapper, `<Source>Mapper` by default.
---@field package? string
---@field indent string
---@field root? string Project root.
---@field java integer
---@field mapstruct boolean
---@field spring boolean
---@field back boolean Also map from the target to the source.
---@field lists boolean
---@field update boolean
---@field factory boolean

---@class java-tools.mapstruct.File
---@field path string
---@field text string

local OPTIONS = {
  { key = 'back', label = 'The way back: map the target to the source', on = true },
  { key = 'lists', label = 'Variants for lists', on = true },
  { key = 'update', label = 'An update method that copies onto an existing source', on = false },
  { key = 'factory', label = 'A static from() on the new record instead of a toDto method', on = false },
}

---The files that make up the mapper: the new DTO when there is one, then the mapper.
---@param o java-tools.mapstruct.Opts
---@return java-tools.mapstruct.File[]
function M.files(o)
  local out = {}
  local dir = vim.fs.dirname(o.source.path)
  local package = o.package or o.source.file.package
  local target = o.target
  local made = o.dto and o.java >= 16 and not o.mapstruct

  if o.dto then
    local text = dto.render {
      name = o.dto.name,
      package = package,
      fields = o.dto.fields,
      source = o.source,
      source_var = plan.names(o.source.type, { name = o.dto.name }).source_var,
      java = o.java,
      factory = o.factory and made,
      indent = o.indent,
      root = o.root,
    }

    local file = scanner.scan(text)
    target = { type = file.all_types[1], file = file, path = vim.fs.joinpath(dir, o.dto.name .. '.java') }
    out[#out + 1] = { path = target.path, text = text }
  end

  local name = o.name or o.source.type.name .. 'Mapper'
  local render = require('java-tools.tools.mapstruct.' .. (o.mapstruct and 'interface' or 'plain'))

  local text = render.render(vim.tbl_extend('force', o, {
    target = target,
    name = name,
    package = package,
    factory = o.factory and made,
  }))

  if text then
    out[#out + 1] = { path = vim.fs.joinpath(dir, name .. '.java'), text = text }
  end

  return out
end

---The innermost class or record around a row of a buffer.
---@param buf integer
---@param row integer 0-based
---@return java-tools.java.TypeEntry|nil
local function type_at(buf, row)
  local text = table.concat(vim.api.nvim_buf_get_lines(buf, 0, -1, false), '\n')
  local file = scanner.scan(text)
  local t = require('java-tools.tools.generate.builder').type_at(file, text, row)

  return t and { type = t, file = file, path = vim.api.nvim_buf_get_name(buf) }
end

---Every class and record of the project except the source, the closest names first.
---@param model java-tools.index.Model
---@param source java-tools.java.TypeEntry
---@return java-tools.java.TypeEntry[]
local function candidates(model, source)
  local out = {}

  for _, entries in pairs(model.types) do
    for _, e in ipairs(entries) do
      if (e.type.kind == 'class' or e.type.kind == 'record') and e.type ~= source.type and not e.type.outer then
        out[#out + 1] = e
      end
    end
  end

  table.sort(out, function(a, b)
    return a.type.qualified < b.type.qualified
  end)

  return names.rank(source.type.name, out, function(e)
    return e.type.name
  end)
end

---Asks which options apply to this mapper.
---@param o java-tools.mapstruct.Opts
---@return boolean
local function ask_options(o)
  local ui = require('java-tools.core.ui')
  local shown = vim.tbl_filter(function(opt)
    return opt.key ~= 'factory' or (o.dto and not o.mapstruct and o.java >= 16)
  end, OPTIONS)

  local picked = ui.pick_many(shown, 'Mapper options', function(opt)
    return opt.label
  end, function(opt)
    return opt.on
  end)

  if not picked then
    return false
  end

  for _, opt in ipairs(OPTIONS) do
    o[opt.key] = false
  end

  for _, opt in ipairs(picked) do
    o[opt.key] = true
  end

  return true
end

---Asks for the target: a type of the project, or a new DTO and the fields it takes.
---@param o java-tools.mapstruct.Opts
---@return boolean
local function ask_target(o)
  local ui = require('java-tools.core.ui')
  local existing = candidates(o.model, o.source)
  local choice = ui.pick_one(vim.list_extend({ false }, existing), 'Map ' .. o.source.type.name .. ' to', function(e)
    return e and (e.type.name .. '  ' .. (e.file.package or '')) or ('New DTO: ' .. o.source.type.name .. 'Dto')
  end)

  if choice == nil then
    return false
  elseif choice then
    o.target = choice

    return true
  end

  local name = ui.input('Name of the DTO', o.source.type.name .. 'Dto')
  local fields = name
    and ui.pick_many(properties.read(o.model, o.source), 'DTO fields', function(p)
      return p.type .. ' ' .. p.name
    end)

  o.dto = name and fields and { name = name, fields = fields } or nil

  return o.dto ~= nil
end

---Writes the files, refusing to replace one that exists.
---@param files java-tools.mapstruct.File[]
---@return boolean
local function write(files)
  for _, f in ipairs(files) do
    if util.exists(f.path) then
      util.error(vim.fs.basename(f.path) .. ' already exists')

      return false
    end
  end

  for _, f in ipairs(files) do
    vim.fn.writefile(vim.split((f.text:gsub('\n$', '')), '\n'), f.path)
    require('java-tools.java.index').update(f.path)
  end

  return true
end

---Writes a mapper for the type around the cursor, or a row of a buffer.
---@param at? { buf: integer, row: integer }
function M.run(at)
  local buf = at and at.buf or vim.api.nvim_get_current_buf()
  local row = at and at.row or vim.api.nvim_win_get_cursor(0)[1] - 1
  local project = require('java-tools.core.project').of(buf)
  local root = project.root

  require('java-tools.core.async').run(function()
    local model = require('java-tools.java.index').model(root)
    local source = type_at(buf, row)

    if not source then
      util.warn('Put the cursor in a class or record')

      return
    end

    ---@type java-tools.mapstruct.Opts
    local o = {
      model = model,
      source = source,
      root = root,
      indent = vim.bo[buf].expandtab and string.rep(' ', vim.fn.shiftwidth()) or '\t',
      java = require('java-tools.core.version').java(project.java_version) or 17,
      mapstruct = project.uses.mapstruct == true,
      spring = project.uses.spring_boot == true,
    }

    if not ask_target(o) or not ask_options(o) then
      return
    end

    local files = M.files(o)

    if #files > 0 and write(files) then
      vim.cmd.edit(vim.fn.fnameescape(files[#files].path))
    end
  end)
end

return M
