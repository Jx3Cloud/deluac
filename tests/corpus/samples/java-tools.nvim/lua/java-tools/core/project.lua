---@mod java-tools.project project facts
---
---@brief [[
---What a project is built with and what it uses, read from its build files without
---running Maven or Gradle. Tools use it to decide whether to wake up at all, so a
---plain Java library never starts the Spring server or parses SQL.
---
---Facts are cached per root and recomputed when a build file's mtime changes.
---@brief ]]

local util = require('java-tools.core.util')
local version = require('java-tools.core.version')

local M = {}

---@class java-tools.Project
---@field root string
---@field build 'maven'|'gradle'|'none'
---@field build_files string[] Every pom.xml or build.gradle(.kts) of the build, root first.
---@field wrapper string|nil ./mvnw or ./gradlew when present.
---@field kotlin_dsl boolean
---@field text string All build files joined, for cheap `uses` checks.
---@field java_version string|nil From <java.version>, maven.compiler.release, toolchain or sourceCompatibility.
---@field spring_boot string|nil Spring Boot version, when it is a Spring Boot project.
---@field gradle_version string|nil Version of the Gradle wrapper.
---@field versions java-tools.Versions Major versions of the libraries tools adapt to.
---@field uses table<string, boolean> What the project depends on, see `FEATURES`.
---@field stamp string Changes whenever a build file changes.

---@class java-tools.Versions
---@field boot? integer Spring Boot major.
---@field security? integer Spring Security major: 5 with Boot 2, 6 with Boot 3, 7 with Boot 4.
---@field security_version? string Spring Security major.minor, like `6.3`: explicit, or the one the Boot minor ships.
---@field hibernate? integer Hibernate ORM major: 5, 6 or 7.
---@field jackson? integer Jackson major: 3 from Boot 4 (tools.jackson), else 2.
---@field junit? integer JUnit Jupiter major: 6 from Boot 4, else 5.
---@field jakarta boolean jakarta.* namespaces rather than javax.*.

---Artifact fragments that mark a feature. A project uses a feature when any appears in its build files.
M.FEATURES = {
  spring_boot = { 'spring-boot' },
  web = { 'spring-boot-starter-web', 'spring-boot-starter-webmvc', 'spring-webmvc', 'spring-boot-starter-webflux' },
  jpa = { 'spring-boot-starter-data-jpa', 'jakarta.persistence', 'hibernate-core', 'javax.persistence' },
  jdbc = { 'spring-boot-starter-jdbc', 'spring-jdbc', 'spring-boot-starter-data-jdbc' },
  flyway = { 'flyway' },
  redis = { 'spring-boot-starter-data-redis', 'spring-data-redis', 'jedis', 'lettuce' },
  liquibase = { 'liquibase' },
  thymeleaf = { 'thymeleaf' },
  lombok = { 'lombok' },
  security = { 'spring-boot-starter-security', 'spring-security' },
  actuator = { 'spring-boot-starter-actuator' },
  validation = { 'spring-boot-starter-validation', 'jakarta.validation' },
  mapstruct = { 'mapstruct' },
  testcontainers = { 'testcontainers' },
  docker_compose = { 'spring-boot-docker-compose' },
  modulith = { 'spring-modulith' },
  junit = { 'junit' },
  -- spring-boot-starter-test ships Mockito and AssertJ.
  mockito = { 'mockito', 'spring-boot-starter-test' },
  assertj = { 'assertj', 'spring-boot-starter-test' },
  devtools = { 'spring-boot-devtools' },
  aop = { 'spring-boot-starter-aop', 'spring-aop', 'aspectjweaver', 'spring-boot-starter-aspectj' },
}

local cache = {} ---@type table<string, java-tools.Project>

---@param root string
---@return string[]
local function find_build_files(root)
  local files = {}

  for _, name in ipairs { 'pom.xml', 'build.gradle.kts', 'build.gradle', 'settings.gradle.kts', 'settings.gradle' } do
    local p = vim.fs.joinpath(root, name)

    if util.exists(p) then
      table.insert(files, p)
    end
  end

  -- Modules one or two levels down.
  for name, kind in
    vim.fs.dir(root, {
      depth = 2,
      skip = function(d)
        local base = vim.fs.basename(d)
        return not (base:match('^%.') or base == 'src' or base == 'target' or base == 'build' or base == 'node_modules')
      end,
    })
  do
    if kind == 'file' and name:find('/') then
      local base = vim.fs.basename(name)

      if base == 'pom.xml' or base == 'build.gradle' or base == 'build.gradle.kts' then
        table.insert(files, vim.fs.joinpath(root, name))
      end
    end
  end

  -- Gradle version catalogs list dependencies by alias, the default libs one and named ones.
  vim.list_extend(files, util.glob(vim.fs.joinpath(root, 'gradle'), '*.versions.toml'))

  -- The wrapper version decides which JDKs can run Gradle.
  local wrapper = vim.fs.joinpath(root, 'gradle', 'wrapper', 'gradle-wrapper.properties')

  if util.exists(wrapper) then
    table.insert(files, wrapper)
  end

  return files
end

---@param files string[]
---@return string
local function stamp_of(files)
  local parts = {}

  for _, f in ipairs(files) do
    table.insert(parts, f .. '@' .. tostring(util.mtime(f)))
  end

  return table.concat(parts, '|')
end

---@param text string
---@return string|nil
local function java_version(text)
  return text:match('<java%.version>%s*([%d.]+)%s*</java%.version>')
    or text:match('<maven%.compiler%.release>%s*([%d.]+)')
    or text:match('<maven%.compiler%.source>%s*([%d.]+)')
    or text:match('<release>%s*([%d.]+)%s*</release>')
    or text:match('languageVersion%s*[=.]%s*JavaLanguageVersion%.of%((%d+)%)')
    or text:match('languageVersion%.set%(JavaLanguageVersion%.of%((%d+)%)%)')
    or text:match('sourceCompatibility%s*=%s*[\'"]?JavaVersion%.VERSION_(%d+)')
    or text:match('sourceCompatibility%s*=%s*[\'"]?([%d.]+)')
end

-- What each Spring Boot major ships, so tools adapt to Boot 2, 3 and 4 alike.
local BOOT_SHIPS = {
  [2] = { security = 5, hibernate = 5, jackson = 2, junit = 5 },
  [3] = { security = 6, hibernate = 6, jackson = 2, junit = 5 },
  [4] = { security = 7, hibernate = 7, jackson = 3, junit = 6 },
}

---Versions from the build: an explicit override property wins over what Boot ships.
---@param text string all build files
---@param boot_version string|nil
---@return java-tools.Versions
local function versions_of(text, boot_version)
  local boot = version.major(boot_version)
  local ships = BOOT_SHIPS[boot] or {}

  local function override(name)
    return version.major(text:match('<' .. util.pesc(name) .. '>%s*([%d.]+)'))
      or version.major(text:match(util.pesc(name) .. '%s*=%s*["\']([%d.]+)'))
  end

  -- Each Boot minor ships the Security minor of the same number: Boot 2.7 has 5.7,
  -- Boot 3.3 has 6.3, Boot 4.1 has 7.1.
  local explicit = text:match('<spring%-security%.version>%s*(%d+%.%d+)')
    or text:match('spring%-security%.version%s*=%s*["\']?(%d+%.%d+)')
  local parsed = version.parse(boot_version)
  local security_version = explicit or (parsed and ships.security and ('%d.%d'):format(ships.security, parsed.minor))

  return {
    boot = boot,
    security = override('spring-security.version') or ships.security,
    security_version = security_version,
    hibernate = override('hibernate.version') or ships.hibernate,
    jackson = override('jackson-bom.version') or ships.jackson,
    junit = override('junit-jupiter.version') or ships.junit,
    jakarta = (boot and boot >= 3) or (not boot and text:find('jakarta.', 1, true) ~= nil),
  }
end

---A `${name}` placeholder resolved from the build's properties, a few levels deep:
---`<name>value</name>` in a pom, or `name=value` in gradle.properties.
---@param text string all build files
---@param v string|nil
---@return string|nil
local function resolve(text, v)
  for _ = 1, 5 do
    local name = v and v:match('^%${([^}]+)}$')

    if not name then
      break
    end

    local p = util.pesc(name)
    v = text:match('<' .. p .. '>%s*([^<%s]+)%s*</' .. p .. '>') or text:match('\n%s*' .. p .. '%s*=%s*([^\n%s]+)')
  end

  return v and not v:find('${', 1, true) and v or nil
end

M.resolve = resolve

---@param text string
---@return string|nil
local function boot_version(text)
  return text:match('<artifactId>spring%-boot%-starter%-parent</artifactId>%s*<version>([^<]+)</version>')
    or text:match('<artifactId>spring%-boot%-dependencies</artifactId>%s*<version>([^<]+)</version>')
    or text:match('id%s*%(?%s*[\'"]org%.springframework%.boot[\'"]%s*%)?%s*version%s*[\'"]([^\'"]+)')
    or text:match('springframework%.boot[\'"]%)%s*version%s*[\'"]([^\'"]+)')
    or text:match('spring%-boot%s*=%s*"([^"]+)"')
    -- A parent of its own, like JHipster's, that names the Boot version in a property.
    or text:match('<spring%-boot%.version>%s*([^<%s]+)%s*</spring%-boot%.version>')
    or text:match('springBootVersion%s*=%s*[\'"]([^\'"]+)')
    or text:match('org%.springframework%.boot:spring%-boot%-dependencies:([%w.%-]+)')
end

---Facts about the project `root`.
---@param root string
---@return java-tools.Project
function M.get(root)
  local cached = cache[root]
  local files = cached and cached.build_files or find_build_files(root)
  local stamp = stamp_of(files)

  if cached and cached.stamp == stamp then
    return cached
  end

  files = find_build_files(root)
  stamp = stamp_of(files)

  local texts = {}

  for _, f in ipairs(files) do
    table.insert(texts, util.read_file(f) or '')
  end

  local text = table.concat(texts, '\n')
  local build = 'none'

  for _, f in ipairs(files) do
    local base = vim.fs.basename(f)

    if base == 'pom.xml' then
      build = 'maven'
      break
    elseif base:match('^build%.gradle') or base:match('^settings%.gradle') then
      build = 'gradle'
      break
    end
  end

  local wrapper

  if build == 'maven' and util.exists(vim.fs.joinpath(root, 'mvnw')) then
    wrapper = vim.fs.joinpath(root, 'mvnw')
  elseif build == 'gradle' and util.exists(vim.fs.joinpath(root, 'gradlew')) then
    wrapper = vim.fs.joinpath(root, 'gradlew')
  end

  local uses = {}

  for feature, needles in pairs(M.FEATURES) do
    for _, n in ipairs(needles) do
      if text:find(n, 1, true) then
        uses[feature] = true
        break
      end
    end
  end

  -- Flyway also counts when migrations exist, even with the dependency in a parent POM.
  if not uses.flyway and util.is_dir(vim.fs.joinpath(root, 'src', 'main', 'resources', 'db', 'migration')) then
    uses.flyway = true
  end

  local boot = uses.spring_boot and resolve(text, boot_version(text)) or nil
  local project = {
    root = root,
    build = build,
    build_files = files,
    wrapper = wrapper,
    kotlin_dsl = vim.iter(files):any(function(f)
      return f:match('%.kts$') ~= nil
    end),
    text = text,
    java_version = resolve(text, java_version(text)),
    spring_boot = boot,
    gradle_version = build == 'gradle' and text:match('gradle%-([%d.]+)%-%a+%.zip') or nil,
    versions = versions_of(text, boot),
    uses = uses,
    stamp = stamp,
  }

  cache[root] = project

  return project
end

---The project root of a file, like `jdtls.root` finds it.
---@param path string
---@return string
function M.root(path)
  return require('java-tools.core.jdtls').root(path)
end

---The project root of a buffer or path. An unnamed buffer belongs to the project of the
---working directory.
---@param buf_or_path? integer|string
---@return string
function M.root_of(buf_or_path)
  local path = type(buf_or_path) == 'string' and buf_or_path or vim.api.nvim_buf_get_name(buf_or_path or 0)

  if path == '' then
    path = vim.fs.joinpath(vim.fn.getcwd(), 'x')
  end

  return M.root(path)
end

---Facts about the project of a buffer or path.
---@param buf_or_path? integer|string
---@return java-tools.Project
function M.of(buf_or_path)
  return M.get(M.root_of(buf_or_path))
end

---Whether the project of `buf` uses a feature.
---@param feature string
---@param buf? integer
---@return boolean
function M.uses(feature, buf)
  return M.of(buf).uses[feature] == true
end

---Source roots of a project: src/main/java, src/test/java and the same in each module.
---@param root string
---@param kind? 'main'|'test'|'resources'|'test-resources'
---@return string[]
function M.source_dirs(root, kind)
  local rel = ({
    main = 'src/main/java',
    test = 'src/test/java',
    resources = 'src/main/resources',
    ['test-resources'] = 'src/test/resources',
  })[kind or 'main']
  local dirs = {}

  for _, f in ipairs(M.get(root).build_files) do
    local dir = vim.fs.joinpath(vim.fs.dirname(f), rel)

    if util.is_dir(dir) and not vim.list_contains(dirs, dir) then
      table.insert(dirs, dir)
    end
  end

  return dirs
end

---The start of a build command: the wrapper when there is one, else mvn or gradle.
---A wrapper committed without its execute bit runs through sh, the way the user
---would run it, instead of failing with a permission error.
---@param root string
---@return string[]|nil
function M.build_cmd(root)
  local p = M.get(root)

  if p.wrapper then
    if vim.fn.executable(p.wrapper) == 1 or util.is_win then
      return { p.wrapper }
    end

    return { 'sh', p.wrapper }
  end

  if p.build == 'maven' then
    return { 'mvn' }
  elseif p.build == 'gradle' then
    return { 'gradle' }
  end
end

function M.clear()
  cache = {}
  require('java-tools.core.jdtls.root').forget()
end

return M
