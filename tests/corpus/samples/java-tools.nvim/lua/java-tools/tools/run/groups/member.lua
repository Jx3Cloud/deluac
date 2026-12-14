---@mod java-tools.tools.run.groups.member one service of a group
---
---@brief [[
---Works out what a group member needs to start: the port it listens on, its run
---configuration and its main class.
---@brief ]]

local configs = require('java-tools.tools.run.configs')

local M = {}

---The port a member will listen on.
---@param m java-tools.run.Member
---@return integer
function M.port_of(m)
  if m.port then
    return m.port
  end

  if m.env and tonumber(m.env.SERVER_PORT or '') then
    return tonumber(m.env.SERVER_PORT) --[[@as integer]]
  end

  local resources = vim.fs.joinpath(m.dir, 'src', 'main', 'resources')
  local profiles = m.profiles and vim.split(m.profiles, '%s*,%s*', { trimempty = true }) or nil
  local ok, cfg = pcall(require('java-tools.tools.database.props').load, resources, profiles)

  return ok and tonumber(cfg.props['server.port'] or '') or 8080
end

---The run configuration of a member.
---@param m java-tools.run.Member
---@return java-tools.run.Config
function M.config_of(m)
  local saved = configs.get(m.root, m.name)
  local env = vim.tbl_extend('force', {}, saved and saved.env or {}, m.env or {})

  if m.port then
    env.SERVER_PORT = tostring(m.port)
  end

  return vim.tbl_extend('force', saved or {}, {
    name = m.name,
    type = 'spring-boot',
    main = m.main or (saved and saved.main),
    profiles = m.profiles or (saved and saved.profiles),
    env = env,
    cwd = m.dir,
    build_before = saved == nil or saved.build_before,
  })
end

---The @SpringBootApplication class of a member, from the project index.
---@param m java-tools.run.Member
---@return string|nil
function M.main_class(m)
  local index = require('java-tools.java.index')

  if not index.is_built(m.root) then
    return nil
  end

  for _, list in pairs(index.model(m.root).types) do
    for _, entry in ipairs(list) do
      if vim.startswith(entry.path, m.dir .. '/') then
        for _, a in ipairs(entry.type.annotations) do
          if a.name == 'SpringBootApplication' then
            return entry.type.qualified
          end
        end
      end
    end
  end
end

return M
