---@mod java-tools.tools.spring.beans.graph.scope Bean graph scope
---
---@brief [[
---What the graph needs to know about the project's types: every type a class can be
---assigned to, the packages component scan covers, and a bean's class in the index.
---@brief ]]

local scanner = require('java-tools.java.scanner')

local M = {}

---Every simple type `name` can be assigned to inside the project: itself, its
---superclasses and interfaces, transitively.
---@param model java-tools.index.Model
---@param name string
---@return table<string, boolean>
function M.supertypes(model, name)
  local out = { [name] = true }
  local queue = { name }

  while #queue > 0 do
    local cur = table.remove(queue)

    for _, entry in ipairs(model.types[cur] or {}) do
      local parents = vim.list_extend(vim.list_slice(entry.type.extends), entry.type.implements)

      for _, p in ipairs(parents) do
        local s = scanner.simple(p)

        if not out[s] then
          out[s] = true
          table.insert(queue, s)
        end
      end
    end
  end

  return out
end

---Packages component scan covers, from @SpringBootApplication or @ComponentScan.
---@param model java-tools.index.Model
---@return string[]
function M.scan_bases(model)
  local bases = {}

  for _, list in pairs(model.types) do
    for _, entry in ipairs(list) do
      local t = entry.type
      local app = scanner.find(t.annotations, 'SpringBootApplication')
      local scan = scanner.find(t.annotations, 'ComponentScan')

      for _, ann in ipairs { app, scan } do
        if ann then
          local explicit = scanner.arg_strings(ann, ann == app and 'scanBasePackages' or 'basePackages')

          if #explicit == 0 and ann == scan then
            explicit = scanner.arg_strings(ann, 'value')
          end

          if #explicit > 0 then
            vim.list_extend(bases, explicit)
          elseif entry.file.package then
            table.insert(bases, entry.file.package)
          end
        end
      end
    end
  end

  return bases
end

---@param bases string[]
---@param package string|nil
---@return boolean
function M.in_scan(bases, package)
  if #bases == 0 then
    return true
  end

  package = package or ''

  for _, b in ipairs(bases) do
    if package == b or vim.startswith(package, b .. '.') then
      return true
    end
  end

  return false
end

---The class entry of a bean in the index, found by name and file.
---@param model java-tools.index.Model
---@param name string
---@param path string
---@return { type: java-tools.java.Type, file: java-tools.java.File, path: string }|nil
function M.entry_of(model, name, path)
  for _, entry in ipairs(model.types[name] or {}) do
    if entry.path == path then
      return entry
    end
  end
end

---@param anns java-tools.java.Annotation[]

return M
