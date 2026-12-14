---@mod java-tools.tools.testcontainers.modules what the Testcontainers modules start
---
---@brief [[
---For each kind of container Testcontainers has a module for: the Java classes and image
---names that mean it, the port it listens on, the environment its module sets by default,
---and the Spring properties `@ServiceConnection` fills from it. The same table drives
---`docker run`, the database tool's datasources, hover and the checks.
---@brief ]]

local M = {}

---@class java-tools.tc.Kind
---@field name string
---@field classes string[] Testcontainers classes of the module.
---@field images string[] Image names, without registry and tag, that mean this kind.
---@field tag string Tag to suggest for an image that has none.
---@field port integer
---@field defaults table<string, string> What the module uses when the test sets nothing.
---@field env_names table<string, string[]> Environment variables that carry each setting.
---@field fixed? table<string, string> Environment the image always needs.
---@field jdbc? string URL format: port, then database.
---@field driver? string Name shown for the datasource.
---@field redis? boolean
---@field ready? { text: string, times: integer } Log line that shows it accepts connections, and how often.
---@field advertise? fun(host_port: integer): table<string, string> Environment for a broker that must
--- know the host port it is reached on before it starts. The port is then mapped one to one.
---@field props { [1]: string, [2]: string }[] Property and the supplier, `{c}` is the container.

local JDBC_PROPS = {
  { 'spring.datasource.url', '{c}::getJdbcUrl' },
  { 'spring.datasource.username', '{c}::getUsername' },
  { 'spring.datasource.password', '{c}::getPassword' },
}

---@type java-tools.tc.Kind[]
M.KINDS = {
  {
    name = 'postgres',
    classes = { 'PostgreSQLContainer' },
    images = { 'postgres' },
    tag = '17',
    port = 5432,
    defaults = { database = 'test', username = 'test', password = 'test' },
    env_names = { database = { 'POSTGRES_DB' }, username = { 'POSTGRES_USER' }, password = { 'POSTGRES_PASSWORD' } },
    jdbc = 'jdbc:postgresql://localhost:%d/%s',
    -- The first start-up of the image runs a server that closes again before the real one opens.
    ready = { text = 'database system is ready to accept connections', times = 2 },
    props = JDBC_PROPS,
  },
  {
    name = 'mysql',
    classes = { 'MySQLContainer' },
    images = { 'mysql' },
    tag = '8.4',
    port = 3306,
    defaults = { database = 'test', username = 'test', password = 'test' },
    env_names = {
      database = { 'MYSQL_DATABASE' },
      username = { 'MYSQL_USER' },
      password = { 'MYSQL_PASSWORD', 'MYSQL_ROOT_PASSWORD' },
    },
    jdbc = 'jdbc:mysql://localhost:%d/%s',
    ready = { text = 'port: 3306', times = 1 },
    props = JDBC_PROPS,
  },
  {
    name = 'mariadb',
    classes = { 'MariaDBContainer' },
    images = { 'mariadb' },
    tag = '11',
    port = 3306,
    defaults = { database = 'test', username = 'test', password = 'test' },
    env_names = {
      database = { 'MARIADB_DATABASE' },
      username = { 'MARIADB_USER' },
      password = { 'MARIADB_PASSWORD', 'MARIADB_ROOT_PASSWORD' },
    },
    jdbc = 'jdbc:mariadb://localhost:%d/%s',
    ready = { text = 'port: 3306', times = 1 },
    props = JDBC_PROPS,
  },
  {
    name = 'mssql',
    classes = { 'MSSQLServerContainer' },
    images = { 'mssql/server' },
    tag = '2022-latest',
    port = 1433,
    defaults = { username = 'sa', password = 'A_Str0ng_Required_Password' },
    env_names = { password = { 'MSSQL_SA_PASSWORD' } },
    fixed = { ACCEPT_EULA = 'Y' },
    ready = { text = 'SQL Server is now ready for client connections', times = 1 },
    jdbc = 'jdbc:sqlserver://localhost:%d;encrypt=false;trustServerCertificate=true',
    props = JDBC_PROPS,
  },
  {
    name = 'oracle',
    classes = { 'OracleContainer' },
    images = { 'gvenzl/oracle-free', 'gvenzl/oracle-xe' },
    tag = 'slim-faststart',
    port = 1521,
    defaults = { database = 'freepdb1', username = 'test', password = 'test' },
    env_names = { username = { 'APP_USER' }, password = { 'APP_USER_PASSWORD', 'ORACLE_PASSWORD' } },
    jdbc = 'jdbc:oracle:thin:@localhost:%d/%s',
    ready = { text = 'DATABASE IS READY TO USE!', times = 1 },
    props = JDBC_PROPS,
  },
  {
    name = 'redis',
    classes = { 'RedisContainer' },
    images = { 'redis', 'valkey/valkey' },
    tag = '7',
    port = 6379,
    defaults = {},
    env_names = {},
    redis = true,
    ready = { text = 'Ready to accept connections', times = 1 },
    props = {
      { 'spring.data.redis.host', '{c}::getHost' },
      { 'spring.data.redis.port', '() -> {c}.getMappedPort(6379)' },
    },
  },
  {
    name = 'rabbitmq',
    classes = { 'RabbitMQContainer' },
    images = { 'rabbitmq' },
    tag = '3.13',
    port = 5672,
    defaults = {},
    env_names = {},
    ready = { text = 'Server startup complete', times = 1 },
    props = {
      { 'spring.rabbitmq.host', '{c}::getHost' },
      { 'spring.rabbitmq.port', '() -> {c}.getAmqpPort()' },
      { 'spring.rabbitmq.username', '{c}::getAdminUsername' },
      { 'spring.rabbitmq.password', '{c}::getAdminPassword' },
    },
  },
  {
    name = 'kafka',
    classes = { 'KafkaContainer', 'ConfluentKafkaContainer' },
    images = { 'apache/kafka', 'confluentinc/cp-kafka' },
    tag = '3.8.0',
    port = 9092,
    defaults = {},
    env_names = {},
    -- The module starts the broker with a script that learns its mapped port. Picking the
    -- host port first does the same: a single KRaft node that advertises that port.
    advertise = function(host_port)
      return {
        CLUSTER_ID = 'MkU3OEVBNTcwNTJENDM2Qk',
        KAFKA_NODE_ID = '1',
        KAFKA_PROCESS_ROLES = 'broker,controller',
        KAFKA_LISTENERS = 'PLAINTEXT://:9092,CONTROLLER://:9093',
        KAFKA_ADVERTISED_LISTENERS = 'PLAINTEXT://localhost:' .. host_port,
        KAFKA_CONTROLLER_LISTENER_NAMES = 'CONTROLLER',
        KAFKA_LISTENER_SECURITY_PROTOCOL_MAP = 'CONTROLLER:PLAINTEXT,PLAINTEXT:PLAINTEXT',
        KAFKA_CONTROLLER_QUORUM_VOTERS = '1@localhost:9093',
        KAFKA_OFFSETS_TOPIC_REPLICATION_FACTOR = '1',
        KAFKA_TRANSACTION_STATE_LOG_REPLICATION_FACTOR = '1',
        KAFKA_TRANSACTION_STATE_LOG_MIN_ISR = '1',
        KAFKA_GROUP_INITIAL_REBALANCE_DELAY_MS = '0',
      }
    end,
    ready = { text = 'Kafka Server started', times = 1 },
    props = { { 'spring.kafka.bootstrap-servers', '{c}::getBootstrapServers' } },
  },
}

---The class name without a package or type arguments.
---@param ty string
---@return string
local function class_of(ty)
  return require('java-tools.java.scanner').simple(ty)
end

---Image name without registry and tag: `ghcr.io/x/postgres:17` gives `x/postgres`.
---@param image string
---@return string
function M.image_name(image)
  local name = image:gsub('@.*$', ''):gsub(':[^/:]*$', '')

  return (name:gsub('^[^/]*[.:][^/]*/', ''))
end

---The tag of an image, or nil when it has none. A digest counts as a pin.
---@param image string
---@return string|nil
function M.tag(image)
  if image:find('@sha256:', 1, true) then
    return 'digest'
  end

  return image:match('^[^@]*/[^/:]*:([^/]*)$') or image:match('^[^/]*:([^/]*)$')
end

---@param name string|nil
---@return java-tools.tc.Kind|nil
function M.by_name(name)
  for _, kind in ipairs(M.KINDS) do
    if kind.name == name then
      return kind
    end
  end
end

---Whether an image name is `img`, perhaps under another namespace.
---@param name string
---@param img string
---@return boolean
local function is_image(name, img)
  return name == img or vim.endswith(name, '/' .. img) or vim.startswith(name:match('[^/]*$'), img .. '-')
end

---The kind a container is: by its Testcontainers class, else by its image.
---@param class string|nil Type of the field or bean, possibly generic.
---@param image string|nil
---@return java-tools.tc.Kind|nil
function M.kind(class, image)
  local simple = class and class_of(class)
  local name = image and M.image_name(image):lower()

  for _, kind in ipairs(M.KINDS) do
    if simple and vim.list_contains(kind.classes, simple) then
      return kind
    end
  end

  for _, kind in ipairs(M.KINDS) do
    for _, img in ipairs(kind.images) do
      if name and is_image(name, img) then
        return kind
      end
    end
  end
end

---The settings a container ends up with: what the test set over the module's defaults.
---@param kind java-tools.tc.Kind
---@param set table<string, string>|nil
---@return table<string, string>
function M.settings(kind, set)
  return vim.tbl_extend('force', kind.defaults, set or {})
end

---Environment of `docker run` for a kind, the way its module sets it.
---@param kind java-tools.tc.Kind
---@param settings table<string, string>
---@param extra? table<string, string> Variables the test sets with `withEnv`.
---@return table<string, string>
function M.env(kind, settings, extra)
  local env = vim.deepcopy(kind.fixed or {})

  for role, names in pairs(kind.env_names) do
    for _, name in ipairs(names) do
      env[name] = settings[role]
    end
  end

  return vim.tbl_extend('force', env, extra or {})
end

---The settings a running container was started with, read back from its environment.
---@param kind java-tools.tc.Kind
---@param env table<string, string>
---@return table<string, string>
function M.settings_from(kind, env)
  local settings = vim.deepcopy(kind.defaults)

  for role, names in pairs(kind.env_names) do
    settings[role] = env[names[1]] or settings[role]
  end

  return settings
end

---Where to connect on the host.
---@param kind java-tools.tc.Kind
---@param settings table<string, string>
---@param port integer Mapped host port.
---@return string|nil url JDBC URL, for the kinds that have one.
function M.jdbc_url(kind, settings, port)
  return kind.jdbc and kind.jdbc:format(port, settings.database or '') or nil
end

---Properties `@ServiceConnection` fills for a kind.
---@param kind java-tools.tc.Kind
---@return string[]
function M.property_names(kind)
  return vim.tbl_map(function(p)
    return p[1]
  end, kind.props)
end

return M
