---@mod java-tools.tools.spring.modulith.inspect module boundary checks
---
---@brief [[
---What `ApplicationModules.verify()` would fail on, flagged on the import or the fully
---qualified name in code that causes it, while you type:
---
---  - a type in another module's internal package
---  - a module its allowedDependencies don't list
---  - modules that depend on each other in a cycle
---@brief ]]

local model_mod = require('java-tools.tools.spring.modulith.model')
local scanner = require('java-tools.java.scanner')

local M = {}

local cache = setmetatable({}, { __mode = 'k' })

---Package and simple name an import refers to. Nested types and static members are
---cut back to their top-level type.
---@param import string Like `com.shop.orders.internal.Repo` or `com.shop.orders.*`.
---@return string pkg, string name `*` for a wildcard.
function M.target(import)
  local parts = vim.split(import, '.', { plain = true })

  for i, seg in ipairs(parts) do
    if seg:match('^%u') then
      return table.concat(parts, '.', 1, i - 1), seg
    end
  end

  return table.concat(parts, '.', 1, #parts - 1), parts[#parts]
end

---@class java-tools.modulith.Reference
---@field import string
---@field to string Module referred to.
---@field pkg string
---@field name string
---@field iface string|nil Interface it goes through, nil when internal.

---References from code of module `from` to other modules, through its imports.
---@param structure java-tools.modulith.Structure
---@param from string
---@param imports string[]
---@return java-tools.modulith.Reference[]
function M.references(structure, from, imports)
  local out = {}

  for _, import in ipairs(imports) do
    local pkg, name = M.target(import)
    local to = model_mod.split(structure.base, pkg)
    local mod = to and structure.modules[to]

    if mod and to ~= from then
      table.insert(
        out,
        { import = import, to = to, pkg = pkg, name = name, iface = model_mod.exposed_as(mod, pkg, name) }
      )
    end
  end

  return out
end

---Fully qualified names under `base` used in code, like `new com.shop.orders.Order()`,
---outside the package and import lines.
---@param text string
---@param base string
---@return { name: string, s: integer }[]
function M.qualified(text, base)
  local out = {}

  if base == '' or not text:find(base .. '.', 1, true) then
    return out
  end

  local toks = scanner.tokenize(text)
  local first = vim.split(base, '.', { plain = true })[1]
  local i, skip = 1, false

  while i <= #toks do
    local t = toks[i]

    if t.t == 'ident' and (t.v == 'package' or t.v == 'import') then
      skip = true
    elseif t.v == ';' then
      skip = false
    elseif not skip and t.t == 'ident' and t.v == first and (not toks[i - 1] or toks[i - 1].v ~= '.') then
      local parts, j = { t.v }, i

      while toks[j + 1] and toks[j + 1].v == '.' and toks[j + 2] and toks[j + 2].t == 'ident' do
        j = j + 2
        table.insert(parts, toks[j].v)
      end

      local name = table.concat(parts, '.')

      if vim.startswith(name, base .. '.') then
        table.insert(out, { name = name, s = t.s })
      end

      i = j
    end

    i = i + 1
  end

  return out
end

---Module dependencies from every main source file, and the cycles among them.
---@param root string
---@param structure java-tools.modulith.Structure
---@return table<string, table<string, boolean>> deps, string[][] cycles
function M.dependencies(root, structure)
  if cache[structure] then
    return cache[structure].deps, cache[structure].cycles
  end

  local deps = {}

  for name in pairs(structure.modules) do
    deps[name] = {}
  end

  for path, entry in pairs(require('java-tools.java.index').get(root).files) do
    local from = path:find('/src/main/', 1, true) and model_mod.split(structure.base, entry.file.package)

    if from and deps[from] then
      local imports = vim.list_extend(vim.list_slice(entry.file.imports), entry.file.static_imports)

      for _, q in ipairs(M.qualified(require('java-tools.core.util').file_text(path) or '', structure.base)) do
        table.insert(imports, q.name)
      end

      for _, ref in ipairs(M.references(structure, from, imports)) do
        deps[from][ref.to] = true
      end
    end
  end

  for name, mod in pairs(structure.modules) do
    mod.uses = deps[name]
  end

  local cycles, state, stack = {}, {}, {}
  local reported = {}

  local function visit(n)
    state[n] = 'open'
    table.insert(stack, n)

    for _, next in ipairs(vim.tbl_keys(deps[n] or {})) do
      if state[next] == 'open' then
        local cycle, on = {}, false

        for _, s in ipairs(stack) do
          on = on or s == next

          if on then
            table.insert(cycle, s)
          end
        end

        local sorted = vim.list_slice(cycle)
        table.sort(sorted)
        local key = table.concat(sorted, ',')

        if not reported[key] then
          reported[key] = true
          table.insert(cycles, cycle)
        end
      elseif not state[next] then
        visit(next)
      end
    end

    table.remove(stack)
    state[n] = 'done'
  end

  for _, name in ipairs(structure.names) do
    if not state[name] then
      visit(name)
    end
  end

  cache[structure] = { deps = deps, cycles = cycles }

  return deps, cycles
end

---Where an import sits in the buffer.
---@param lines string[]
---@param import string
---@return integer|nil row, integer col
local function import_position(lines, import)
  for i, line in ipairs(lines) do
    local s = line:find(import, 1, true)

    if s and line:match('^%s*import%s') then
      return i - 1, s - 1
    end
  end
end

---Diagnostics for one file.
---@param root string
---@param structure java-tools.modulith.Structure
---@param file java-tools.java.File
---@param path string
---@param lines string[]
---@return { row: integer, col: integer, end_col: integer, severity: integer, message: string, code: string }[]
function M.file(root, structure, file, path, lines)
  local from = path:find('/src/main/', 1, true) and model_mod.split(structure.base, file.package)
  local mod = from and structure.modules[from]

  if not mod then
    return {}
  end

  local _, cycles = M.dependencies(root, structure)
  local in_cycle = {}

  for _, cycle in ipairs(cycles) do
    for i, n in ipairs(cycle) do
      if n == from then
        in_cycle[cycle[i % #cycle + 1]] = cycle
      end
    end
  end

  local d = {}
  local imports = vim.list_extend(vim.list_slice(file.imports), file.static_imports)
  local at = {}

  for i, import in ipairs(imports) do
    local row, col = import_position(lines, import)
    at[i] = row and { row = row, col = col }
  end

  local text = table.concat(lines, '\n')
  local starts = scanner.line_starts(text)

  for _, q in ipairs(M.qualified(text, structure.base)) do
    local row, col = scanner.rc(starts, q.s)
    table.insert(imports, q.name)
    at[#imports] = { row = row, col = col }
  end

  for i, import in ipairs(imports) do
    for _, ref in ipairs(M.references(structure, from, { import })) do
      local where = at[i]
      local message, code, severity

      if ref.iface == nil then
        message = ("%s is internal to module '%s'. Use its API in %s, or expose %s with @NamedInterface."):format(
          ref.name == '*' and ref.pkg or ref.name,
          ref.to,
          structure.modules[ref.to].package,
          ref.pkg
        )
        code, severity = 'modulith.internal', vim.diagnostic.severity.ERROR
      elseif not model_mod.allowed(mod, ref.to, ref.iface) then
        message = ("Module '%s' may only depend on %s, not '%s'."):format(
          from,
          #mod.allowed > 0 and table.concat(mod.allowed, ', ') or 'nothing',
          ref.iface == '' and ref.to or (ref.to .. '::' .. ref.iface)
        )
        code, severity = 'modulith.not-allowed', vim.diagnostic.severity.ERROR
      elseif in_cycle[ref.to] then
        local cycle = in_cycle[ref.to]
        message = ('Modules depend on each other in a cycle: %s → %s.'):format(table.concat(cycle, ' → '), cycle[1])
        code, severity = 'modulith.cycle', vim.diagnostic.severity.WARN
      end

      if message and where then
        table.insert(d, {
          row = where.row,
          col = where.col,
          end_col = where.col + #ref.import,
          severity = severity,
          message = message,
          code = code,
        })
      end
    end
  end

  return d
end

return M
