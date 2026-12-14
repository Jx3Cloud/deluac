---@mod java-tools.tools.database.props Spring config files
---
---@brief [[
---Reads application.properties and application.yml the way Spring Boot does, closely
---enough to find datasources: flat keys, YAML documents split by `---` with their
---`spring.config.activate.on-profile`, profile files, and `${NAME:default}` placeholders
---resolved from other keys and the environment.
---@brief ]]

local properties = require('java-tools.tools.database.props.properties')
local resolve = require('java-tools.tools.database.props.resolve')
local yaml = require('java-tools.tools.database.props.yaml')

local M = {}

M.parse_properties = properties.parse_properties
M.parse_yaml = yaml.parse_yaml
M.resolve = resolve.resolve

---The profile a YAML document or properties file applies to, nil for always.
---@param doc table<string, string>
---@return string|nil
local function doc_profile(doc)
  return doc['spring.config.activate.on-profile'] or doc['spring.profiles']
end

---Relaxed environment lookup: `spring.datasource.url` also matches SPRING_DATASOURCE_URL.
---@param env table<string, string>
---@param name string
---@return string|nil
local function env_lookup(env, name)
  return env[name] or env[(name:gsub('[.%-]', '_'):upper())]
end

---@class java-tools.db.Config
---@field props table<string, string> Merged and resolved.
---@field profiles string[] Active profiles.
---@field files string[] Files read, in order.

---Reads the Spring config of a resources folder for the given profiles.
---@param dir string src/main/resources
---@param profiles? string[] Active profiles. Defaults to spring.profiles.active.
---@param env? table<string, string> Defaults to the process environment.
---@param read? fun(path: string): string|nil
---@return java-tools.db.Config
function M.load(dir, profiles, env, read)
  env = env or vim.fn.environ()
  read = read
    or function(p)
      local fd = io.open(p, 'rb')

      if not fd then
        return nil
      end

      local s = fd:read('*a')
      fd:close()

      return s
    end

  local merged = {}
  local files = {}

  local function read_docs(name)
    local docs = {}

    for _, ext in ipairs { 'properties', 'yml', 'yaml' } do
      local path = dir .. '/' .. name .. '.' .. ext
      local text = read(path)

      if text then
        table.insert(files, path)

        if ext == 'properties' then
          -- `#---` splits a .properties file into documents too.
          for _, part in ipairs(vim.split(text, '\n#%-%-%-[^\n]*\n')) do
            table.insert(docs, properties.parse_properties(part))
          end
        else
          vim.list_extend(docs, yaml.parse_yaml(text))
        end
      end
    end

    return docs
  end

  local base = read_docs('application')

  -- Profiles: given, or from the environment, or from the files themselves.
  if not profiles then
    local active = env.SPRING_PROFILES_ACTIVE

    if not active then
      for _, doc in ipairs(base) do
        if not doc_profile(doc) and doc['spring.profiles.active'] then
          active = doc['spring.profiles.active']
        end
      end
    end

    profiles = {}

    for p in (active or ''):gmatch('[^,%s]+') do
      table.insert(profiles, p)
    end
  end

  local function applies(doc)
    local p = doc_profile(doc)

    if not p then
      return true
    end

    for want in p:gmatch('[^,%s]+') do
      local negate = want:sub(1, 1) == '!'
      local name = negate and want:sub(2) or want
      local on = vim.list_contains(profiles, name)

      if on ~= negate then
        return true
      end
    end

    return false
  end

  for _, doc in ipairs(base) do
    if applies(doc) then
      merged = vim.tbl_extend('force', merged, doc)
    end
  end

  for _, p in ipairs(profiles) do
    for _, doc in ipairs(read_docs('application-' .. p)) do
      if applies(doc) then
        merged = vim.tbl_extend('force', merged, doc)
      end
    end
  end

  local function lookup(name)
    return env_lookup(env, name) or merged[name]
  end

  local resolved = {}

  for k, v in pairs(merged) do
    -- Environment variables override files, as with Spring's relaxed binding.
    resolved[k] = resolve.resolve(env_lookup(env, k) or v, lookup)
  end

  return { props = resolved, profiles = profiles, files = files }
end

return M
