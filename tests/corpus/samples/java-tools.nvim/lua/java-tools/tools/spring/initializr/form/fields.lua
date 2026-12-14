---@mod java-tools.tools.spring.initializr.form.fields Initializr form fields
---
---@brief [[
---The fields of the form for each mode, and how the value of a field is shown.
---@brief ]]

local M = {}

M.TYPES = {
  { 'maven-project', 'Maven' },
  { 'gradle-project', 'Gradle (Groovy)' },
  { 'gradle-project-kotlin', 'Gradle (Kotlin)' },
}

---@param s java-tools.initializr.State
---@return table[]
function M.fields(s)
  local list = {
    { key = 'type', label = 'Project' },
    { key = 'language', label = 'Language' },
    { key = 'bootVersion', label = 'Spring Boot' },
    { key = 'javaVersion', label = 'Java' },
    { key = 'packaging', label = 'Packaging' },
    { key = 'configurationFileFormat', label = 'Config' },
    { key = 'groupId', label = 'Group' },
    { key = 'artifactId', label = 'Artifact' },
    { key = 'name', label = 'Name' },
    { key = 'description', label = 'Description' },
    { key = 'packageName', label = 'Package' },
  }

  if s.mode == 'add' then
    -- Only what decides which starters fit.
    return { list[1], list[2] }
  end

  return list
end

---@param s java-tools.initializr.State
---@param key string
---@return string
function M.show_value(s, key)
  local v = s.req[key] or ''

  if key == 'language' then
    return ({ java = 'Java', kotlin = 'Kotlin', groovy = 'Groovy' })[v ~= '' and v or 'java']
  elseif key == 'configurationFileFormat' then
    return v == 'yaml' and 'application.yaml' or 'application.properties'
  elseif key == 'javaVersion' and v ~= '' and not require('java-tools.core.runtimes').jdk(tonumber(v)) then
    return v .. '  (not installed, offered after generating)'
  end

  if key == 'type' then
    for _, t in ipairs(M.TYPES) do
      if t[1] == v then
        return t[2]
      end
    end
  end

  return v
end

return M
