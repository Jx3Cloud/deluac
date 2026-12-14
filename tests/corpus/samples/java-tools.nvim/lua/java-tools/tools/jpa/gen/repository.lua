---@mod java-tools.tools.jpa.gen.repository Repository generator
---
---@brief [[
---Writes a Spring Data repository for an entity.
---@brief ]]

local async = require('java-tools.core.async')
local files = require('java-tools.tools.jpa.gen.files')

local index = files.index
local pick_entity = files.pick_entity
local package_dir = files.package_dir
local package_for = files.package_for
local create = files.create

local M = {}

---@param root string
---@param name? string
function M.repository(root, name)
  async.run(function()
    local ent = pick_entity(root, name)

    if not ent then
      return
    end

    local m = index().model(root)
    local pkg = package_for(m, ent, 'repository')
    local id_type = ent.id and require('java-tools.java.scanner').simple(ent.id.type) or 'Long'
    local cls = ent.class .. 'Repository'
    local imports = { ent.qualified, 'org.springframework.data.jpa.repository.JpaRepository' }

    if id_type == 'UUID' then
      table.insert(imports, 'java.util.UUID')
    end

    local lines = require('java-tools.java.imports').header(pkg, imports, { root = root })

    vim.list_extend(lines, {
      ('public interface %s extends JpaRepository<%s, %s> {'):format(cls, ent.class, id_type),
      '}',
    })

    local path = vim.fs.joinpath(package_dir(ent.path, ent.file.package or '', pkg), cls .. '.java')
    create(path, lines)
  end)
end

return M
