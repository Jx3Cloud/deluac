---@mod java-tools.tools.jpa.gen.dto DTO generator
---
---@brief [[
---Writes a record, class or interface projection from the attributes picked from an
---entity.
---@brief ]]

local async = require('java-tools.core.async')
local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')
local files = require('java-tools.tools.jpa.gen.files')

local index = files.index
local pick_entity = files.pick_entity
local package_dir = files.package_dir
local package_for = files.package_for
local create = files.create

local M = {}

---@param root string
---@param name? string
function M.dto(root, name)
  async.run(function()
    local ent = pick_entity(root, name)

    if not ent then
      return
    end

    local attrs = vim.tbl_filter(function(a)
      return a.kind ~= 'transient'
    end, ent.attributes)

    local picked = ui.pick_many(attrs, 'Attributes of ' .. ent.class, function(a)
      return a.name .. ': ' .. a.type .. (a.relation and ('  @' .. a.relation) or '')
    end, function(a)
      return a.kind ~= 'relation'
    end)

    if not picked or #picked == 0 then
      return
    end

    local uses_lombok = require('java-tools.core.project').get(root).uses.lombok
    local kinds = { 'record', 'interface projection', 'class' }

    if uses_lombok then
      table.insert(kinds, 'class with Lombok')
    end

    local kind = ui.pick_one(kinds, 'Kind')

    if not kind then
      return
    end

    local default = ent.class .. (kind == 'interface projection' and 'View' or 'Dto')
    local cls = ui.input('Name', default)

    if not cls then
      return
    end

    local m = index().model(root)
    local pkg = package_for(m, ent, kind == 'interface projection' and 'projection' or 'dto')

    -- Relations become the target's id, the way JPA Buddy flattens them.
    local fields = {}
    local imports = {}

    for _, a in ipairs(picked) do
      local ty = a.type
      local nm = a.name

      if a.kind == 'relation' and not a.collection then
        local target = m.entities[a.target]
        ty = target and target.id and require('java-tools.java.scanner').simple(target.id.type) or 'Long'
        nm = a.name .. 'Id'
      elseif a.kind == 'relation' then
        ty = 'java.util.Set<Long>'
        nm = a.name:gsub('s$', '') .. 'Ids'
      end

      fields[#fields + 1] = { type = ty, name = nm }

      -- Carry over imports the entity file has for these types.
      for _, imp in ipairs(ent.file.imports) do
        local last = imp:match('([%w_]+)$')

        if ty:find(last, 1, true) and not imports[imp] then
          imports[imp] = true
        end
      end
    end

    local imp_list = vim.tbl_keys(imports)

    if kind == 'class with Lombok' then
      vim.list_extend(imp_list, { 'lombok.AllArgsConstructor', 'lombok.Data', 'lombok.NoArgsConstructor' })
    end

    local lines = require('java-tools.java.imports').header(pkg, imp_list, { root = root })

    lines[#lines + 1] = ('/** %s of {@link %s}. */'):format(
      kind == 'interface projection' and 'Projection' or 'DTO',
      ent.qualified
    )

    if kind == 'record' then
      local params = vim.tbl_map(function(f)
        return f.type .. ' ' .. f.name
      end, fields)
      lines[#lines + 1] = ('public record %s('):format(cls)

      for i, p in ipairs(params) do
        lines[#lines + 1] = '        ' .. p .. (i < #params and ',' or '')
      end

      lines[#lines + 1] = ') {'
      lines[#lines + 1] = '}'
    elseif kind == 'interface projection' then
      lines[#lines + 1] = ('public interface %s {'):format(cls)

      for _, f in ipairs(fields) do
        local getter = (f.type == 'boolean' and 'is' or 'get') .. util.upper_first(f.name)
        lines[#lines + 1] = ('    %s %s();'):format(f.type, getter)
        lines[#lines + 1] = ''
      end

      if lines[#lines] == '' then
        lines[#lines] = nil
      end

      lines[#lines + 1] = '}'
    elseif kind == 'class with Lombok' then
      vim.list_extend(lines, { '@Data', '@NoArgsConstructor', '@AllArgsConstructor' })
      lines[#lines + 1] = ('public class %s {'):format(cls)

      for _, f in ipairs(fields) do
        lines[#lines + 1] = ('    private %s %s;'):format(f.type, f.name)
      end

      lines[#lines + 1] = '}'
    else
      lines[#lines + 1] = ('public class %s {'):format(cls)

      for _, f in ipairs(fields) do
        lines[#lines + 1] = ('    private %s %s;'):format(f.type, f.name)
      end

      lines[#lines + 1] = ''
      lines[#lines + 1] = ('    public %s() {'):format(cls)
      lines[#lines + 1] = '    }'

      for _, f in ipairs(fields) do
        local cap = util.upper_first(f.name)
        vim.list_extend(lines, {
          '',
          ('    public %s %s%s() {'):format(f.type, f.type == 'boolean' and 'is' or 'get', cap),
          ('        return %s;'):format(f.name),
          '    }',
          '',
          ('    public void set%s(%s %s) {'):format(cap, f.type, f.name),
          ('        this.%s = %s;'):format(f.name, f.name),
          '    }',
        })
      end

      lines[#lines + 1] = '}'
    end

    create(vim.fs.joinpath(package_dir(ent.path, ent.file.package or '', pkg), cls .. '.java'), lines)
  end)
end

return M
