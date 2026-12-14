---@mod java-tools.tools.run.configs.text run configurations as text
---
---@brief [[
---Turns a configuration into `key: value` lines for the edit buffer and back, and splits
---a command-line string into words.
---@brief ]]

local M = {}

local FIELDS = {
  { 'name', 'Name' },
  { 'type', 'Type (application, spring-boot, junit, source)' },
  { 'main', 'Main class' },
  { 'project', 'Project (module)' },
  { 'profiles', 'Active profiles' },
  { 'vm_options', 'VM options' },
  { 'args', 'Program arguments' },
  { 'cwd', 'Working directory' },
  { 'jdk', 'JDK home' },
  { 'runner', 'Runner (java, build)' },
  { 'build_before', 'Build before launch (true, false)' },
  { 'test_class', 'Test class' },
  { 'test_method', 'Test method' },
}

---A config as editable `key: value` lines.
---@param cfg java-tools.run.Config
---@return string[]
function M.to_lines(cfg)
  local lines = {
    '# Edit the values and :write. Empty values are left out. Lines with # are ignored.',
    '# Env vars are `env.NAME: value`, one per line.',
    '',
  }

  for _, f in ipairs(FIELDS) do
    local v = cfg[f[1]]

    if f[1]:match('^test_') and cfg.type ~= 'junit' and v == nil then
      goto continue
    end

    table.insert(lines, ('# %s'):format(f[2]))

    if type(v) == 'boolean' then
      v = tostring(v)
    end

    table.insert(lines, ('%s: %s'):format(f[1], v or ''))

    ::continue::
  end

  table.insert(lines, '')
  table.insert(lines, '# Environment variables')

  local keys = vim.tbl_keys(cfg.env or {})
  table.sort(keys)

  for _, k in ipairs(keys) do
    table.insert(lines, ('env.%s: %s'):format(k, cfg.env[k]))
  end

  table.insert(lines, 'env.: ')

  return lines
end

---Parses `key: value` lines back into a config.
---@param lines string[]
---@return java-tools.run.Config
function M.from_lines(lines)
  local cfg = { env = {} }

  for _, line in ipairs(lines) do
    if not line:match('^%s*#') then
      local k, v = line:match('^%s*([%w_.]+)%s*:%s?(.*)$')

      if k then
        v = vim.trim(v)

        if k:match('^env%.') then
          local name = k:sub(5)

          if name ~= '' then
            cfg.env[name] = v
          end
        elseif v ~= '' then
          if v == 'true' then
            cfg[k] = true
          elseif v == 'false' then
            cfg[k] = false
          else
            cfg[k] = v
          end
        end
      end
    end
  end

  if next(cfg.env) == nil then
    cfg.env = nil
  end

  return cfg
end

---Splits a command-line string into words, honouring quotes.
---@param s string|nil
---@return string[]
function M.words(s)
  local out = {}

  if not s or s == '' then
    return out
  end

  local cur, quote = {}, nil
  local had = false

  for ch in s:gmatch('.') do
    if quote then
      if ch == quote then
        quote = nil
      else
        table.insert(cur, ch)
      end
    elseif ch == '"' or ch == "'" then
      quote = ch
      had = true
    elseif ch:match('%s') then
      if #cur > 0 or had then
        table.insert(out, table.concat(cur))
        cur = {}
        had = false
      end
    else
      table.insert(cur, ch)
    end
  end

  if #cur > 0 or had then
    table.insert(out, table.concat(cur))
  end

  return out
end

return M
