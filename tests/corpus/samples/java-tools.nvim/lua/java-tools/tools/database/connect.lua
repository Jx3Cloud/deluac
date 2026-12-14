---@mod java-tools.tools.database.connect opening a connection
---
---@brief [[
---Connects a datasource through the helper process: the checks first (no parameter that
---runs code, the host answered for), then the driver, then the password, asked once for a
---saved connection that needs it.
---@brief ]]

local jdbc = require('java-tools.tools.database.jdbc')
local ui = require('java-tools.core.ui')

local M = {}

local session_passwords = require('java-tools.tools.database.sources').session_passwords

---Connects a datasource that passed the checks of `connect`.
---@param root string
---@param src java-tools.db.Source
---@param driver table
---@param cb fun(info: table|nil, err: string|nil)
local function connect_trusted(root, src, driver, cb)
  local function with_jars(jars)
    jdbc.ensure(root, jars, function(p, err)
      if not p then
        return cb(nil, err)
      end

      local password = src.password or session_passwords[src.id]

      local function go(pw)
        local msg = {
          op = 'connect',
          conn = src.id,
          url = src.url,
          user = src.user,
          password = pw,
          driver = src.driver or driver.class,
        }

        jdbc.send(root, vim.deepcopy(msg), function(res)
          if not res.ok then
            -- A wrong or missing password: ask once, then try again.
            local auth = (res.error or ''):lower()

            if
              pw == nil
              and src.saved
              and (auth:find('password') or auth:find('authentication') or auth:find('access denied'))
            then
              ui.prompt({ prompt = 'Password for ' .. src.name .. ': ' }, function(typed)
                if typed then
                  session_passwords[src.id] = typed
                  go(typed)
                else
                  cb(nil, res.error)
                end
              end)

              return
            end

            return cb(nil, res.error)
          end

          if pw and not src.password then
            session_passwords[src.id] = pw
          end

          p.connected[src.id] = res
          p.connects[src.id] = msg
          cb(res)
        end)
      end

      go(password)
    end)
  end

  require('java-tools.tools.database.drivers').find(root, driver, function(jars)
    if #jars > 0 then
      return with_jars(jars)
    end

    vim.ui.select({ 'Download it from Maven Central', 'Cancel' }, {
      prompt = ('No %s JDBC driver in the project or the local Maven/Gradle caches'):format(driver.name),
    }, function(choice)
      if choice ~= 'Download it from Maven Central' then
        return cb(nil, 'No ' .. driver.name .. ' driver')
      end

      require('java-tools.tools.database.drivers').download(driver, function(jar, err)
        if not jar then
          return cb(nil, err)
        end

        with_jars { jar }
      end)
    end)
  end)
end

---Connects a datasource, finding its driver and asking for a password when needed.
---@param root string
---@param src java-tools.db.Source
---@param cb fun(info: table|nil, err: string|nil)
function M.connect(root, src, cb)
  local connected = jdbc.connected(root, src.id)

  if connected then
    return cb(connected)
  end

  local sources = require('java-tools.tools.database.sources')
  local driver = sources.driver_for(src.url)

  if not driver then
    return cb(nil, 'No known driver for ' .. src.url)
  end

  require('java-tools.tools.database.sources.trust').gate(src, function(err)
    if err then
      return cb(nil, err)
    end

    connect_trusted(root, src, driver, cb)
  end)
end

return M
