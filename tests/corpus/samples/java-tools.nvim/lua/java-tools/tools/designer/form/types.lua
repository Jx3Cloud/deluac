---@mod java-tools.tools.designer.form.types attribute types and names

local util = require('java-tools.core.util')

local M = {}

---Java types offered for new attributes, with the import they need.
M.JAVA = {
  { 'String' },
  { 'Long' },
  { 'Integer' },
  { 'Boolean' },
  { 'Double' },
  { 'BigDecimal', 'java.math.BigDecimal' },
  { 'LocalDate', 'java.time.LocalDate' },
  { 'LocalDateTime', 'java.time.LocalDateTime' },
  { 'Instant', 'java.time.Instant' },
  { 'OffsetDateTime', 'java.time.OffsetDateTime' },
  { 'UUID', 'java.util.UUID' },
  { 'byte[]' },
  { 'long' },
  { 'int' },
  { 'boolean' },
}

M.RELATIONS = { 'ManyToOne', 'OneToMany', 'OneToOne', 'ManyToMany' }

---A plural field name: `order` gives `orders`, `category` gives `categories`.
M.plural = require('java-tools.core.util').plural

---Imports for a type: a JDK type, or a project type in another package.
---@param model java-tools.index.Model
---@param name string
---@return string[]
function M.imports(model, name)
  for _, t in ipairs(M.JAVA) do
    if t[1] == name then
      return t[2] and { t[2] } or {}
    end
  end

  local list = model.types[name]

  if list and list[1] then
    return { list[1].type.qualified }
  end

  return {}
end

---Types a new attribute can have: the Java ones, the project's enums and embeddables.
---@param model java-tools.index.Model
---@return { label: string, kind: 'java'|'enum'|'embeddable' }[]
function M.choices(model)
  local list = {}

  for _, t in ipairs(M.JAVA) do
    list[#list + 1] = { label = t[1], kind = 'java' }
  end

  local enums = {}

  for name, types in pairs(model.types) do
    if types[1] and types[1].type.kind == 'enum' then
      enums[#enums + 1] = name
    end
  end

  table.sort(enums)

  for _, name in ipairs(enums) do
    list[#list + 1] = { label = name, kind = 'enum' }
  end

  local embeddables = vim.tbl_keys(model.embeddables)
  table.sort(embeddables)

  for _, name in ipairs(embeddables) do
    list[#list + 1] = { label = name, kind = 'embeddable' }
  end

  return list
end

---Whether a name can be a Java field.
---@param name string|nil
---@return boolean
function M.valid_name(name)
  return name ~= nil and name:match('^[%a_][%w_]*$') ~= nil
end

---Column name for a field, the way Spring's default naming strategy writes it.
---@param name string
---@return string
function M.column(name)
  return util.snake(name)
end

return M
