---@mod java-tools.tools.migrate.recipes the upgrades OpenRewrite offers
---
---@brief [[
---A catalog of OpenRewrite's own recipes and the rule that decides when each one fits a
---project, judged from the facts in |java-tools.project|. Nothing here rewrites code:
---a recipe is only a name and the artifacts that hold it.
---@brief ]]

local libs = require('java-tools.tools.test.libs')
local version = require('java-tools.core.version')

local M = {}

M.GROUP = 'org.openrewrite.recipe'

---@class java-tools.migrate.Recipe
---@field id string Short name, stable across versions.
---@field title string
---@field desc string One line for the picker.
---@field recipe string Fully qualified OpenRewrite recipe name.
---@field artifacts string[] Artifacts of `GROUP` that hold it and what it uses.
---@field fits fun(p: java-tools.Project): boolean

local SPRING = { 'rewrite-spring', 'rewrite-migrate-java' }

---Minor of the Spring Boot version, 0 when unknown.
---@param p java-tools.Project
---@return integer
local function boot_minor(p)
  local parsed = version.parse(p.spring_boot)
  return parsed and parsed.minor or 0
end

---The Java release of the build, nil when it names none.
---@param p java-tools.Project
---@return integer|nil
local function java(p)
  return version.java(p.java_version)
end

---Whether the project has javax.* namespaces to move, outside a Boot 2 build that has to
---move to Boot 3 first.
---@param p java-tools.Project
---@return boolean
local function javax(p)
  if p.versions.jakarta or p.versions.boot == 2 then
    return false
  end

  return p.spring_boot ~= nil or p.uses.jpa == true or p.uses.web == true or p.uses.validation == true
end

---Every recipe, newest target first. A library the build manages through Spring Boot is left
---to the Boot recipe, so a Security or Hibernate upgrade shows only when the build sets it.
---@type java-tools.migrate.Recipe[]
M.CATALOG = {
  {
    id = 'boot4',
    title = 'Spring Boot 3.5 to 4.0',
    desc = 'Modular starters, Jackson 3, Security 7 and Hibernate 7 with Spring Framework 7',
    recipe = 'org.openrewrite.java.spring.boot4.UpgradeSpringBoot_4_0',
    artifacts = { 'rewrite-spring' },
    fits = function(p)
      return p.versions.boot == 3 and boot_minor(p) >= 5
    end,
  },
  {
    id = 'hibernate7',
    title = 'Hibernate 6 to 7',
    desc = 'Moves entities and queries to Hibernate ORM 7',
    recipe = 'org.openrewrite.hibernate.MigrateToHibernate71',
    artifacts = { 'rewrite-hibernate' },
    fits = function(p)
      return p.versions.hibernate == 6 and not p.versions.boot
    end,
  },
  {
    id = 'security7',
    title = 'Spring Security 6 to 7',
    desc = 'Lambda DSL only, removed deprecated configurers and the new authorization defaults',
    recipe = 'org.openrewrite.java.spring.security7.UpgradeSpringSecurity_7_0',
    artifacts = { 'rewrite-spring' },
    fits = function(p)
      return p.versions.security == 6 and not p.versions.boot
    end,
  },
  {
    id = 'java25',
    title = 'Java 21 to 25',
    desc = 'Raises the build to Java 25 and fixes what its release notes ask for',
    recipe = 'org.openrewrite.java.migrate.UpgradeToJava25',
    artifacts = { 'rewrite-migrate-java' },
    fits = function(p)
      local n = java(p)
      return n ~= nil and n >= 21 and n < 25
    end,
  },
  {
    id = 'boot3',
    title = 'Spring Boot 2.x or 3.x to 3.5',
    desc = 'Jakarta namespaces, Security 6, Hibernate 6, Java 17 and the renamed properties',
    recipe = 'org.openrewrite.java.spring.boot3.UpgradeSpringBoot_3_5',
    artifacts = SPRING,
    fits = function(p)
      return p.versions.boot == 2 or (p.versions.boot == 3 and boot_minor(p) < 5)
    end,
  },
  {
    id = 'java21',
    title = 'Java 8, 11 or 17 to 21',
    desc = 'Raises the build to Java 21, including every step before it',
    recipe = 'org.openrewrite.java.migrate.UpgradeToJava21',
    artifacts = { 'rewrite-migrate-java' },
    fits = function(p)
      local n = java(p)
      return n ~= nil and n < 21
    end,
  },
  {
    id = 'security6',
    title = 'Spring Security 5 to 6',
    desc = 'SecurityFilterChain beans, the lambda DSL and authorizeHttpRequests',
    recipe = 'org.openrewrite.java.spring.security6.UpgradeSpringSecurity_6_5',
    artifacts = { 'rewrite-spring' },
    fits = function(p)
      return p.versions.security == 5 and p.versions.boot ~= 2
    end,
  },
  {
    id = 'hibernate6',
    title = 'Hibernate 5 to 6',
    desc = 'Type mappings, id generators, query and dialect changes of Hibernate ORM 6',
    recipe = 'org.openrewrite.hibernate.MigrateToHibernate66',
    artifacts = { 'rewrite-hibernate' },
    fits = function(p)
      return p.versions.hibernate == 5 and p.versions.boot ~= 2
    end,
  },
  {
    id = 'jakarta',
    title = 'javax to jakarta',
    desc = 'Moves imports, dependencies and XML descriptors to the jakarta namespaces',
    recipe = 'org.openrewrite.java.migrate.jakarta.JavaxMigrationToJakarta',
    artifacts = { 'rewrite-migrate-java' },
    fits = javax,
  },
  {
    id = 'junit5',
    title = 'JUnit 4 to 5',
    desc = 'Annotations, assertions, rules and runners become their Jupiter equivalents',
    recipe = 'org.openrewrite.java.testing.junit5.JUnit4to5Migration',
    artifacts = { 'rewrite-testing-frameworks' },
    fits = libs.junit4,
  },
  {
    id = 'static',
    title = 'Common static analysis fixes',
    desc = 'Small safe clean-ups: unused imports, missing braces, redundant code',
    recipe = 'org.openrewrite.staticanalysis.CommonStaticAnalysis',
    artifacts = { 'rewrite-static-analysis' },
    fits = function()
      return true
    end,
  },
}

---The recipes that fit a project, newest target first. Without a Maven or Gradle build
---there is nothing to run them through.
---@param p java-tools.Project
---@return java-tools.migrate.Recipe[]
function M.offers(p)
  if p.build == 'none' then
    return {}
  end

  return vim.tbl_filter(function(r)
    return r.fits(p)
  end, M.CATALOG)
end

return M
