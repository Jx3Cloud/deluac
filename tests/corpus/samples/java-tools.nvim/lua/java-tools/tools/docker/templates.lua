---@mod java-tools.tools.docker.templates Docker templates
---@brief [[
---A multi-stage Dockerfile that builds with the project's own wrapper and runs a
---layered Spring Boot jar on a JRE of the project's Java version, plus compose
---services for the usual databases and brokers.
---@brief ]]

local M = {}

---@param project java-tools.Project
---@return string
function M.dockerfile(project)
  local java = tostring(require('java-tools.core.version').java(project.java_version) or 21)
  local maven = project.build == 'maven'
  local build
  local jar

  if maven then
    build = ([[FROM eclipse-temurin:%s-jdk AS build
WORKDIR /workspace
COPY mvnw pom.xml ./
COPY .mvn .mvn
RUN --mount=type=cache,target=/root/.m2 ./mvnw -q dependency:go-offline
COPY src src
RUN --mount=type=cache,target=/root/.m2 ./mvnw -q package -DskipTests
]]):format(java)
    jar = 'target/*.jar'
  else
    local settings = project.kotlin_dsl and 'settings.gradle.kts build.gradle.kts' or 'settings.gradle build.gradle'
    build = ([[FROM eclipse-temurin:%s-jdk AS build
WORKDIR /workspace
COPY gradlew %s ./
COPY gradle gradle
RUN --mount=type=cache,target=/root/.gradle ./gradlew --no-daemon dependencies > /dev/null
COPY src src
RUN --mount=type=cache,target=/root/.gradle ./gradlew --no-daemon bootJar -x test
]]):format(java, settings)
    jar = 'build/libs/*[!plain].jar'
  end

  if not project.uses.spring_boot then
    return build
      .. ([[

FROM eclipse-temurin:%s-jre
WORKDIR /app
RUN useradd --system --uid 1001 app
COPY --from=build /workspace/%s app.jar
USER app
ENTRYPOINT ["java", "-jar", "app.jar"]
]]):format(java, jar)
  end

  return build
    .. ([[

# Split the jar into layers so code changes don't invalidate the dependency layers.
FROM eclipse-temurin:%s-jre AS layers
WORKDIR /layers
COPY --from=build /workspace/%s app.jar
RUN java -Djarmode=tools -jar app.jar extract --layers --launcher --destination extracted

FROM eclipse-temurin:%s-jre
WORKDIR /app
RUN useradd --system --uid 1001 spring
COPY --from=layers /layers/extracted/dependencies/ ./
COPY --from=layers /layers/extracted/spring-boot-loader/ ./
COPY --from=layers /layers/extracted/snapshot-dependencies/ ./
COPY --from=layers /layers/extracted/application/ ./
USER spring
EXPOSE 8080
ENV JAVA_TOOL_OPTIONS="-XX:MaxRAMPercentage=75 -XX:+ExitOnOutOfMemoryError"
ENTRYPOINT ["java", "org.springframework.boot.loader.launch.JarLauncher"]
]]):format(java, jar, java)
end

M.DOCKERIGNORE = [[
.git
.idea
.vscode
*.iml
target/
build/
!build/libs/
.gradle/
node_modules/
logs/
*.log
.env
]]

---Compose services: name, YAML lines, and the Spring properties that reach them.
M.SERVICES = {
  postgres = {
    desc = 'PostgreSQL 17',
    yaml = {
      '  postgres:',
      '    image: postgres:17',
      '    environment:',
      '      POSTGRES_DB: app',
      '      POSTGRES_USER: app',
      '      POSTGRES_PASSWORD: secret',
      '    ports:',
      "      - '5432:5432'",
      '    volumes:',
      '      - postgres-data:/var/lib/postgresql/data',
      '    healthcheck:',
      "      test: ['CMD-SHELL', 'pg_isready -U app']",
      '      interval: 5s',
      '      retries: 10',
    },
    volume = 'postgres-data',
  },
  mysql = {
    desc = 'MySQL 8.4',
    yaml = {
      '  mysql:',
      '    image: mysql:8.4',
      '    environment:',
      '      MYSQL_DATABASE: app',
      '      MYSQL_USER: app',
      '      MYSQL_PASSWORD: secret',
      '      MYSQL_ROOT_PASSWORD: secret',
      '    ports:',
      "      - '3306:3306'",
      '    volumes:',
      '      - mysql-data:/var/lib/mysql',
    },
    volume = 'mysql-data',
  },
  mariadb = {
    desc = 'MariaDB 11',
    yaml = {
      '  mariadb:',
      '    image: mariadb:11',
      '    environment:',
      '      MARIADB_DATABASE: app',
      '      MARIADB_USER: app',
      '      MARIADB_PASSWORD: secret',
      '      MARIADB_ROOT_PASSWORD: secret',
      '    ports:',
      "      - '3306:3306'",
    },
  },
  mongodb = {
    desc = 'MongoDB 8',
    yaml = { '  mongodb:', '    image: mongo:8', '    ports:', "      - '27017:27017'" },
  },
  redis = {
    desc = 'Redis 7',
    yaml = { '  redis:', '    image: redis:7', '    ports:', "      - '6379:6379'" },
  },
  rabbitmq = {
    desc = 'RabbitMQ 4 with the management UI',
    yaml = {
      '  rabbitmq:',
      '    image: rabbitmq:4-management',
      '    ports:',
      "      - '5672:5672'",
      "      - '15672:15672'",
    },
  },
  kafka = {
    desc = 'Apache Kafka (KRaft)',
    yaml = {
      '  kafka:',
      '    image: apache/kafka:3.9.0',
      '    ports:',
      "      - '9092:9092'",
    },
  },
  zipkin = {
    desc = 'Zipkin tracing',
    yaml = { '  zipkin:', '    image: openzipkin/zipkin', '    ports:', "      - '9411:9411'" },
  },
  mailpit = {
    desc = 'Mailpit SMTP server with a web UI',
    yaml = { '  mailpit:', '    image: axllent/mailpit', '    ports:', "      - '1025:1025'", "      - '8025:8025'" },
  },
  keycloak = {
    desc = 'Keycloak for OAuth2 / OIDC',
    yaml = {
      '  keycloak:',
      '    image: quay.io/keycloak/keycloak:26.0',
      '    command: start-dev',
      '    environment:',
      '      KC_BOOTSTRAP_ADMIN_USERNAME: admin',
      '      KC_BOOTSTRAP_ADMIN_PASSWORD: admin',
      '    ports:',
      "      - '8180:8080'",
    },
  },
  app = {
    desc = 'This app, built from the Dockerfile',
    yaml = { '  app:', '    build: .', '    ports:', "      - '8080:8080'" },
  },
}

---Adds services to compose YAML text, creating the file text when empty.
---@param text string
---@param names string[]
---@return string
function M.add_services(text, names)
  local lines = text ~= '' and vim.split(text, '\n', { plain = true }) or { 'services:' }

  while #lines > 0 and lines[#lines] == '' do
    table.remove(lines)
  end

  local services_at, volumes_at

  for i, l in ipairs(lines) do
    if l:match('^services:%s*$') then
      services_at = i
    elseif l:match('^volumes:%s*$') then
      volumes_at = i
    end
  end

  if not services_at then
    table.insert(lines, 1, 'services:')
    services_at = 1

    if volumes_at then
      volumes_at = volumes_at + 1
    end
  end

  -- Services go at the end of the services block.
  local insert_at = #lines + 1

  for i = services_at + 1, #lines do
    if lines[i]:match('^%S') then
      insert_at = i
      break
    end
  end

  local new_volumes = {}

  for _, name in ipairs(names) do
    local s = M.SERVICES[name]
    local exists = false

    for _, l in ipairs(lines) do
      if l:match('^  ' .. name .. ':') then
        exists = true
      end
    end

    if s and not exists then
      for _, l in ipairs(s.yaml) do
        table.insert(lines, insert_at, l)
        insert_at = insert_at + 1
      end

      if volumes_at and volumes_at >= insert_at - #s.yaml then
        volumes_at = volumes_at + #s.yaml
      end

      if s.volume then
        table.insert(new_volumes, s.volume)
      end
    end
  end

  if #new_volumes > 0 then
    if not volumes_at then
      table.insert(lines, '')
      table.insert(lines, 'volumes:')
      volumes_at = #lines
    end

    for _, v in ipairs(new_volumes) do
      table.insert(lines, volumes_at + 1, '  ' .. v .. ':')
    end
  end

  table.insert(lines, '')

  return table.concat(lines, '\n')
end

return M
