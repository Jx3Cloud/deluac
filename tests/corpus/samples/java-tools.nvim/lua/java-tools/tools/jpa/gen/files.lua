---@mod java-tools.tools.jpa.gen.files Generated file helpers
---
---@brief [[
---Shared by the generators: picking an entity, finding the package and folder for a new
---file, and writing it without overwriting anything.
---@brief ]]

local ui = require('java-tools.core.ui')
local util = require('java-tools.core.util')

local M = {}

function M.index()
  return require('java-tools.java.index')
end

---@param root string
---@param name? string
---@return java-tools.index.Entity|nil
function M.pick_entity(root, name)
  local m = M.index().wait(root) and M.index().model(root)

  if name and m.entities[name] then
    return m.entities[name]
  end

  local list = vim.tbl_values(m.entities)
  table.sort(list, function(a, b)
    return a.class < b.class
  end)

  return ui.pick_one(list, 'Entity', function(e)
    return e.class .. '  (' .. e.table .. ')'
  end, true)
end

---Folder of a Java package under the source root that holds `sample`.
---@param sample_path string a file in the source tree
---@param sample_pkg string its package
---@param pkg string the wanted package
---@return string
function M.package_dir(sample_path, sample_pkg, pkg)
  local dir = vim.fs.dirname(sample_path)
  local depth = select(2, sample_pkg:gsub('%.', '')) + 1

  for _ = 1, depth do
    dir = vim.fs.dirname(dir)
  end

  return vim.fs.joinpath(dir, (pkg:gsub('%.', '/')))
end

---Package names that hold entities, whose generated neighbours go next to them.
local ENTITY_PACKAGES = {
  entity = true,
  entities = true,
  model = true,
  models = true,
  domain = true,
  persistence = true,
}

---Package for a new file of a kind: where others of the kind live, or a sibling of the entity package.
---@param m java-tools.index.Model
---@param ent java-tools.index.Entity
---@param kind string like `repository` or `dto`
---@return string
function M.package_for(m, ent, kind)
  local entity_pkg = ent.file.package or ''

  if kind == 'repository' then
    for _, r in ipairs(m.repositories) do
      if r.file.package and util.exists(r.path) then
        return r.file.package
      end
    end
  end

  -- An existing package named after the kind.
  for _, list in pairs(m.types) do
    for _, t in ipairs(list) do
      local pkg = t.file.package or ''
      local named = pkg:match('%.' .. kind .. '$') or pkg:match('%.' .. kind .. 's$')

      -- A file deleted a moment ago can still be in the index.
      if named and util.exists(t.path) then
        return pkg
      end
    end
  end

  -- Entities in `….entity` or `….model` get a sibling package. Entities in the base
  -- package, like `com.example.shop.Book`, get a subpackage, not `com.example.repository`.
  local last = entity_pkg:match('([^.]+)$') or ''
  local base = entity_pkg

  if ENTITY_PACKAGES[last] then
    base = entity_pkg:match('^(.*)%.[^.]+$') or ''
  end

  return base ~= '' and (base .. '.' .. kind) or kind
end

---Writes a new Java file and opens it. Refuses to overwrite.
---@param path string
---@param lines string[]
---@return boolean
function M.create(path, lines)
  if util.exists(path) then
    util.warn(vim.fn.fnamemodify(path, ':~:.') .. ' already exists')
    vim.cmd.edit(vim.fn.fnameescape(path))
    return false
  end

  util.write_file(path, table.concat(lines, '\n') .. '\n')
  vim.cmd.edit(vim.fn.fnameescape(path))
  M.index().update(path)

  return true
end

return M
