---@mod java-tools.tools.run.configs.idea run configurations from .idea
---
---@brief [[
---Reads run configurations from .idea/workspace.xml and .idea/runConfigurations/*.xml,
---with their path macros resolved.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

---@param s string
---@return string
local function unxml(s)
  return (
    s:gsub('&quot;', '"'):gsub('&apos;', "'"):gsub('&lt;', '<'):gsub('&gt;', '>'):gsub('&#10;', '\n'):gsub('&amp;', '&')
  )
end

---Attributes of a tag's attribute text.
---@param text string
---@return table<string, string>
local function attrs(text)
  local out = {}

  for k, v in text:gmatch('([%w_:%-]+)="([^"]*)"') do
    out[k] = unxml(v)
  end

  return out
end

---Replaces .idea path macros like $PROJECT_DIR$.
---@param s string|nil
---@param root string
---@return string|nil
local function macros(s, root)
  if not s then
    return nil
  end

  return (
    s:gsub('%$PROJECT_DIR%$', root)
      :gsub('%$MODULE_DIR%$', root)
      :gsub('%$MODULE_WORKING_DIR%$', root)
      :gsub('%$USER_HOME%$', vim.env.HOME or '~')
  )
end

local TYPES = {
  Application = 'application',
  SpringBootApplicationConfigurationType = 'spring-boot',
  JUnit = 'junit',
}

---Parses every `<configuration>` of a .idea XML file.
---@param xml string
---@param root string
---@return java-tools.run.Config[]
function M.parse_idea(xml, root)
  local list = {}

  for head, body in xml:gmatch('<configuration(%s[^>]-)>(.-)</configuration>') do
    local a = attrs(head)
    local kind = TYPES[a.type or '']

    if kind and a.name and not head:find('default="true"', 1, true) then
      local opt = {}

      for o in body:gmatch('<option(%s[^>]-)/?>') do
        local oa = attrs(o)

        if oa.name and oa.value then
          opt[oa.name] = oa.value
        end
      end

      local env = {}

      for e in body:gmatch('<env(%s[^>]-)/?>') do
        local ea = attrs(e)

        if ea.name then
          env[ea.name] = ea.value or ''
        end
      end

      local module = body:match('<module%s+name="([^"]*)"')

      ---@type java-tools.run.Config
      local cfg = {
        name = a.name,
        type = kind,
        project = module and unxml(module),
        vm_options = opt.VM_PARAMETERS,
        args = opt.PROGRAM_PARAMETERS,
        env = next(env) and env or nil,
        profiles = opt.ACTIVE_PROFILES,
        cwd = macros(opt.WORKING_DIRECTORY, root),
        jdk = opt.ALTERNATIVE_JRE_PATH_ENABLED == 'true' and macros(opt.ALTERNATIVE_JRE_PATH, root) or nil,
        build_before = not body:find('<option name="Make" enabled="false"', 1, true),
        source = 'idea',
      }

      if kind == 'spring-boot' then
        cfg.main = opt.SPRING_BOOT_MAIN_CLASS or opt.MAIN_CLASS_NAME
      elseif kind == 'application' then
        cfg.main = opt.MAIN_CLASS_NAME
      else
        cfg.test_class = opt.MAIN_CLASS_NAME
        cfg.test_method = opt.METHOD_NAME
        cfg.test_package = opt.PACKAGE_NAME
        cfg.test_object = opt.TEST_OBJECT
      end

      table.insert(list, cfg)
    end
  end

  return list
end

---The .idea configurations of a project.
---@param root string
---@return java-tools.run.Config[]
function M.idea(root)
  local list = {}
  local seen = {}

  local files = { vim.fs.joinpath(root, '.idea', 'workspace.xml') }
  vim.list_extend(files, util.glob(vim.fs.joinpath(root, '.idea', 'runConfigurations'), '*.xml'))

  for _, f in ipairs(files) do
    local xml = util.read_file(f)

    if xml then
      -- In workspace.xml only the RunManager component holds configurations.
      local manager = xml:match('<component name="RunManager"[^>]*>(.-)</component>') or xml

      for _, c in ipairs(M.parse_idea(manager, root)) do
        if not seen[c.name] then
          seen[c.name] = true
          table.insert(list, c)
        end
      end
    end
  end

  return list
end

return M
