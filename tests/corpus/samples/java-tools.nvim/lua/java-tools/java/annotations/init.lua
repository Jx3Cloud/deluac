---@mod java-tools.java.annotations annotation docs
---
---@brief [[
---Short descriptions and links to the official docs for the annotations of Spring,
---Spring Data, Spring Boot, Jakarta Persistence, Hibernate, Bean Validation, Lombok,
---JUnit and Mockito. Hover shows them next to what jdtls says.
---@brief ]]

local M = {}

---@class java-tools.java.AnnotationSection
---@field group string Library the annotations belong to, shown in hover.
---@field base string Prefix for the relative doc links.
---@field package string Package prefix, to tell same-named annotations apart by import.
---@field docs table<string, { [1]: string, [2]: string }> Description and link per simple name.

---Areas in the order their annotations are added. A name two libraries share, like Spring and
---Lombok `@Value`, keeps the first under its name and the later one as `Group:Name`.
local AREAS = { 'spring', 'jpa', 'validation', 'lombok', 'test' }

---@type table<string, { [1]: string, [2]: string, group: string }>
M.DOCS = {}

---@type table<string, string>
local PACKAGES = {}

---@param section java-tools.java.AnnotationSection
local function add(section)
  PACKAGES[section.group] = section.package

  for name, v in pairs(section.docs) do
    local url = v[2]

    if url and not url:match('^https?://') then
      url = section.base .. url
    end

    local key = M.DOCS[name] and (section.group .. ':' .. name) or name
    M.DOCS[key] = { v[1], url, group = section.group }
  end
end

for _, area in ipairs(AREAS) do
  for _, section in ipairs(require('java-tools.java.annotations.' .. area)) do
    add(section)
  end
end

---Markdown for an annotation, or nil when it is unknown.
---@param name string Simple name.
---@param imports? string[] Imports of the file, to tell same-named annotations apart.
---@return string|nil
function M.markdown(name, imports)
  local d = M.DOCS[name]

  for _, imp in ipairs(imports or {}) do
    local last = imp:match('([%w_]+)$')

    if last == name or last == '*' then
      for group, pkg in pairs(PACKAGES) do
        local alt = M.DOCS[group .. ':' .. name]

        if alt and vim.startswith(imp, pkg) then
          d = alt
        end
      end
    end
  end

  if not d then
    return nil
  end

  return ('**@%s** · %s\n\n%s\n\n[Docs](%s)'):format(name, d.group, d[1], d[2])
end

return M
