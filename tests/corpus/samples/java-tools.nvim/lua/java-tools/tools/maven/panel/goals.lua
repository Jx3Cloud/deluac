---@mod java-tools.tools.maven.panel.goals known plugin goals
---
---@brief [[
---The goals of plugins most projects use, so the panel lists them without asking Maven,
---and the prefix Maven uses for a plugin on the command line.
---@brief ]]

local M = {}

---Goals of plugins most projects use, so they show without asking Maven.
M.KNOWN_GOALS = {
  ['maven-clean-plugin'] = { 'clean' },
  ['maven-compiler-plugin'] = { 'compile', 'testCompile' },
  ['maven-surefire-plugin'] = { 'test' },
  ['maven-failsafe-plugin'] = { 'integration-test', 'verify' },
  ['maven-jar-plugin'] = { 'jar', 'test-jar' },
  ['maven-install-plugin'] = { 'install' },
  ['maven-deploy-plugin'] = { 'deploy' },
  ['maven-resources-plugin'] = { 'resources', 'testResources' },
  ['maven-dependency-plugin'] = { 'tree', 'analyze', 'resolve', 'copy-dependencies', 'purge-local-repository' },
  ['versions-maven-plugin'] = {
    'display-dependency-updates',
    'display-plugin-updates',
    'display-property-updates',
    'use-latest-releases',
  },
  ['spring-boot-maven-plugin'] = { 'run', 'start', 'stop', 'repackage', 'build-image', 'build-info', 'process-aot' },
  ['flyway-maven-plugin'] = { 'migrate', 'info', 'validate', 'repair', 'clean', 'baseline' },
  ['jacoco-maven-plugin'] = { 'prepare-agent', 'report', 'check' },
  ['native-maven-plugin'] = { 'compile', 'compile-no-fork', 'test' },
  ['maven-javadoc-plugin'] = { 'javadoc', 'jar' },
  ['maven-source-plugin'] = { 'jar', 'jar-no-fork' },
  ['spotless-maven-plugin'] = { 'apply', 'check' },
  ['jib-maven-plugin'] = { 'build', 'dockerBuild', 'buildTar' },
  ['liquibase-maven-plugin'] = { 'update', 'status', 'rollback', 'diff' },
  ['hibernate-enhance-maven-plugin'] = { 'enhance' },
}

---The prefix Maven uses on the command line for a plugin.
---@param a string artifactId
---@return string
function M.prefix(a)
  return a:match('^maven%-(.-)%-plugin$') or a:match('^(.-)%-maven%-plugin$') or a
end

return M
