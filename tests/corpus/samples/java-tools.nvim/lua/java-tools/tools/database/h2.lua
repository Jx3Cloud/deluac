---@mod java-tools.tools.database.h2 in-memory H2 of a running app
---
---@brief [[
---An in-memory H2 database (`jdbc:h2:mem:NAME`) lives inside the app's JVM, so
---nothing outside can open it. Two ways in:
---
---  - When `spring.h2.console.enabled=true`, open the app's H2 console in the
---    browser, with the JDBC URL to paste copied to the clipboard.
---  - Otherwise add a configuration that starts H2's TCP server on port 9092, only
---    for the `dev` profile and only when H2 is on the classpath. Once the app runs
---    with it, the console connects to `jdbc:h2:tcp://localhost:9092/mem:NAME`.
---@brief ]]

local util = require('java-tools.core.util')

local M = {}

M.TCP_PORT = 9092

M.CLASS = 'H2TcpServerConfig'

---The source of the configuration class.
---@param package string
---@return string[]
function M.config_source(package)
  local lines = require('java-tools.java.imports').header(package, {
    'org.springframework.boot.autoconfigure.condition.ConditionalOnClass',
    'org.springframework.context.annotation.Bean',
    'org.springframework.context.annotation.Configuration',
    'org.springframework.context.annotation.Profile',
  })

  return vim.list_extend(lines, {
    '/**',
    ' * Serves the in-memory H2 database over TCP on port ' .. M.TCP_PORT .. ', so database tools',
    ' * outside the app can open it while the app runs with the dev profile.',
    ' */',
    '@Configuration(proxyBeanMethods = false)',
    '@Profile("dev")',
    '@ConditionalOnClass(name = "org.h2.tools.Server")',
    'class ' .. M.CLASS .. ' {',
    '',
    '    // H2 is usually a runtime-only dependency, so the server is looked up by name.',
    '    @Bean(initMethod = "start", destroyMethod = "stop")',
    '    Object h2TcpServer() throws ReflectiveOperationException {',
    '        return Class.forName("org.h2.tools.Server")',
    '            .getMethod("createTcpServer", String[].class)',
    ('            .invoke(null, (Object) new String[] { "-tcp", "-tcpPort", "%d" });'):format(M.TCP_PORT),
    '    }',
    '}',
  })
end

---The JDBC URL that reaches an in-memory database through the app's TCP server.
---@param db string
---@return string
function M.tcp_url(db)
  return ('jdbc:h2:tcp://localhost:%d/mem:%s'):format(M.TCP_PORT, db)
end

---Looks through the Java sources next to a resources folder for the Spring Boot
---application class and an H2 TCP server configuration.
---@param resources string
---@return { java: string, package: string|nil, config: string|nil }
function M.scan(resources)
  local java = vim.fs.joinpath(vim.fs.dirname(resources), 'java')
  local found = { java = java }

  for name, kind in vim.fs.dir(java, { depth = 30 }) do
    if kind == 'file' and name:match('%.java$') then
      local path = vim.fs.joinpath(java, name)
      local text = util.read_file(path) or ''

      if not found.package and text:find('@SpringBootApplication', 1, true) then
        found.package = text:match('\n%s*package%s+([%w_.]+)%s*;') or text:match('^%s*package%s+([%w_.]+)%s*;')
      end

      if not found.config and text:find('createTcpServer', 1, true) then
        found.config = path
      end

      if found.package and found.config then
        break
      end
    end
  end

  return found
end

---Calls back with whether something listens on a local port.
---@param port integer
---@param cb fun(open: boolean)
function M.probe(port, cb)
  local tcp = vim.uv.new_tcp()

  if not tcp then
    cb(false)
    return
  end

  tcp:connect('127.0.0.1', port, function(err)
    tcp:close()
    vim.schedule(function()
      cb(err == nil)
    end)
  end)
end

---In-memory H2 datasources of the project.
---@param root string
---@return java-tools.db.Source[]
local function in_memory(root)
  return vim.tbl_filter(function(s)
    return s.h2 ~= nil
  end, require('java-tools.tools.database.state').sources(root))
end

---Opens the console of the database through the app's TCP server, adding it as a
---saved connection the first time.
---@param root string
---@param src java-tools.db.Source the in-memory datasource
local function connect(root, src)
  local sources = require('java-tools.tools.database.sources')
  local state = require('java-tools.tools.database.state')
  local url = M.tcp_url(src.h2.db)
  local id = vim.fn.sha256(url .. '|' .. (src.user or '')):sub(1, 10)

  if not state.find(root, id) then
    local saved = sources.saved(root)

    table.insert(saved, {
      id = id,
      kind = 'jdbc',
      name = 'H2 mem:' .. src.h2.db .. ' (running app)',
      url = url,
      user = src.user,
      password = src.password,
      save_password = (src.password or '') == '',
      saved = true,
    })
    sources.save(root, saved)
    sources.session_passwords[id] = src.password
  end

  require('java-tools.tools.database.console').open(root, state.find(root, id))
end

---Writes the TCP server configuration next to the application class.
---@param src java-tools.db.Source
---@param found { java: string, package: string|nil }
local function add_config(src, found)
  if not found.package then
    util.warn('No @SpringBootApplication class under ' .. found.java)
    return
  end

  local path = vim.fs.joinpath(found.java, (found.package:gsub('%.', '/')), M.CLASS .. '.java')
  util.write_file(path, table.concat(M.config_source(found.package), '\n') .. '\n')
  vim.cmd.edit(vim.fn.fnameescape(path))
  util.notify(
    ('Added %s. Run the app with the dev profile, then run this again to open %s.'):format(
      M.CLASS,
      M.tcp_url(src.h2.db)
    )
  )
end

---Makes the in-memory database reachable: connects when the app serves it over
---TCP, adds the configuration that does when it is missing.
---@param root string
---@param src java-tools.db.Source
local function reach(root, src)
  local found = M.scan(src.resources)

  M.probe(M.TCP_PORT, function(open)
    if open then
      connect(root, src)
    elseif found.config then
      util.warn(
        ('Nothing listens on port %d. Start the app with the dev profile (%s).'):format(
          M.TCP_PORT,
          vim.fn.fnamemodify(found.config, ':t')
        )
      )
    else
      add_config(src, found)
    end
  end)
end

---Opens the app's H2 console in the browser, the JDBC URL in the clipboard.
---@param src java-tools.db.Source
local function open_console(src)
  local url = ('http://localhost:%d%s'):format(src.h2.port, src.h2.console_path)

  M.probe(src.h2.port, function(open)
    if not open then
      util.warn(('The app is not running on port %d. Start it to use the H2 console.'):format(src.h2.port))
      return
    end

    vim.fn.setreg('+', src.url)
    vim.fn.setreg('"', src.url)
    vim.ui.open(url)
    util.notify(('Opened %s. JDBC URL %s is in the clipboard.'):format(url, src.url))
  end)
end

---The `h2` action: the H2 console when the app has it on, the TCP server otherwise.
---@param root string
function M.open(root)
  local list = in_memory(root)

  if #list == 0 then
    util.notify('No in-memory H2 datasource (jdbc:h2:mem:) in the application properties')
    return
  end

  vim.ui.select(list, {
    prompt = 'In-memory H2',
    format_item = function(s)
      return s.name .. '  ' .. s.origin
    end,
  }, function(src)
    if not src then
      return
    end

    local choices = { 'Connect from Neovim over TCP (port ' .. M.TCP_PORT .. ')' }

    if src.h2.console then
      table.insert(choices, 1, 'Open the H2 console of the app')
    end

    vim.ui.select(choices, { prompt = 'H2 mem:' .. src.h2.db }, function(choice)
      if choice == 'Open the H2 console of the app' then
        open_console(src)
      elseif choice then
        reach(root, src)
      end
    end)
  end)
end

return M
