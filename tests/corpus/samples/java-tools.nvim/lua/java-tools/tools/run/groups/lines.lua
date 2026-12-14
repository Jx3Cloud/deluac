---@mod java-tools.tools.run.groups.lines groups as editable text
---
---@brief [[
---Turns a group into the lines of the edit buffer and reads the lines back, so a group can
---be changed like a text file.
---@brief ]]

local M = {}

---A group as editable lines.
---@param group java-tools.run.Group
---@return string[]
function M.to_lines(group)
  local lines = {
    'name: ' .. group.name,
    'compose: ' .. table.concat(group.compose or {}, ', '),
    '',
    '# Each service may set profiles, port, env (KEY=value, space separated), main.',
  }

  for _, m in ipairs(group.members) do
    table.insert(lines, '')
    table.insert(lines, 'service: ' .. m.name)
    table.insert(lines, '  dir: ' .. m.dir)

    if m.profiles and m.profiles ~= '' then
      table.insert(lines, '  profiles: ' .. m.profiles)
    end

    if m.port then
      table.insert(lines, '  port: ' .. m.port)
    end

    local env = {}

    for k, v in pairs(m.env or {}) do
      table.insert(env, k .. '=' .. v)
    end

    table.sort(env)

    if #env > 0 then
      table.insert(lines, '  env: ' .. table.concat(env, ' '))
    end

    if m.main then
      table.insert(lines, '  main: ' .. m.main)
    end
  end

  return lines
end

---Reads a group from edited lines. Members keep the build root of `known` services.
---@param lines string[]
---@param known table<string, { dir: string, root: string }> Services by name.
---@return java-tools.run.Group|nil group, string|nil err
function M.from_lines(lines, known)
  local group = { members = {} }
  local member

  for _, raw in ipairs(lines) do
    local key, value = raw:match('^%s*([%w_]+):%s*(.-)%s*$')

    if raw:match('^%s*#') then
      key = nil
    end

    if key == 'name' then
      group.name = value
    elseif key == 'compose' then
      group.compose = vim.tbl_filter(function(s)
        return s ~= ''
      end, vim.split(value, '%s*,%s*'))
    elseif key == 'service' then
      local svc = known[value]
      member = { name = value, dir = svc and svc.dir, root = svc and svc.root }
      table.insert(group.members, member)
    elseif member then
      if key == 'dir' then
        member.dir = vim.fs.normalize(value)
        member.root = member.root or member.dir
      elseif key == 'profiles' then
        member.profiles = value ~= '' and value or nil
      elseif key == 'port' then
        member.port = tonumber(value)
      elseif key == 'main' then
        member.main = value ~= '' and value or nil
      elseif key == 'env' then
        member.env = {}

        for k, v in value:gmatch('([%w_.]+)=(%S*)') do
          member.env[k] = v
        end
      end
    end
  end

  if not group.name or group.name == '' then
    return nil, 'A group needs a name'
  end

  for _, m in ipairs(group.members) do
    if not m.dir then
      return nil, ('No service %s in this workspace; give it a dir'):format(m.name)
    end
  end

  return group
end

return M
