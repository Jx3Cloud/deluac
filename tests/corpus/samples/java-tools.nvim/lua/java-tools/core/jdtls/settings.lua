---@mod java-tools.jdtls.settings what jdtls is told at start
---
---@brief [[
---The `java` settings jdtls gets (our defaults, then each tool's, then the user's), the
---extension bundles tools ask it to load, and the extended client capabilities.
---@brief ]]

local config = require('java-tools.config.internal')
local util = require('java-tools.core.util')

local M = {}

---The `java` settings jdtls gets: our defaults, then each tool's, then the user's.
---@param root string
---@return table
function M.settings(root)
  local java = {
    home = nil,
    configuration = {
      updateBuildConfiguration = 'automatic',
      runtimes = require('java-tools.core.runtimes').runtimes(),
    },
    autobuild = { enabled = true },
    maxConcurrentBuilds = math.max(1, math.min(4, #vim.uv.cpu_info())),
    import = {
      maven = { enabled = true, offline = { enabled = false } },
      gradle = { enabled = true, wrapper = { enabled = true }, annotationProcessing = { enabled = true } },
      exclusions = { '**/node_modules/**', '**/.metadata/**', '**/archetype-resources/**', '**/META-INF/maven/**' },
      generatesMetadataFilesAtProjectRoot = false,
    },
    maven = { downloadSources = true, updateSnapshots = false },
    eclipse = { downloadSources = true },
    references = { includeDecompiledSources = true, includeAccessors = true },
    referencesCodeLens = { enabled = true },
    implementationsCodeLens = { enabled = 'all' },
    signatureHelp = { enabled = true, description = { enabled = true } },
    contentProvider = { preferred = 'fernflower' },
    inlayHints = { parameterNames = { enabled = 'literals' }, parameterTypes = { enabled = false } },
    symbols = { includeSourceMethodDeclarations = true },
    format = { enabled = true, onType = { enabled = true }, insertSpaces = true, tabSize = 4 },
    saveActions = { organizeImports = false },
    cleanup = { actionsOnSave = {} },
    completion = {
      enabled = true,
      guessMethodArguments = 'insertBestGuessedArguments',
      postfix = { enabled = true },
      chain = { enabled = true },
      matchCase = 'off',
      lazyResolveTextEdit = { enabled = true },
      maxResults = 0,
      favoriteStaticMembers = {
        'org.junit.jupiter.api.Assertions.*',
        'org.junit.jupiter.api.Assumptions.*',
        'org.junit.jupiter.api.DynamicContainer.*',
        'org.junit.jupiter.api.DynamicTest.*',
        'org.assertj.core.api.Assertions.*',
        'org.mockito.Mockito.*',
        'org.mockito.ArgumentMatchers.*',
        'org.mockito.Answers.*',
        'org.hamcrest.Matchers.*',
        'org.hamcrest.MatcherAssert.*',
        'org.springframework.test.web.servlet.request.MockMvcRequestBuilders.*',
        'org.springframework.test.web.servlet.result.MockMvcResultMatchers.*',
        'org.springframework.test.web.servlet.result.MockMvcResultHandlers.*',
        'java.util.Objects.requireNonNull',
        'java.util.Objects.requireNonNullElse',
        'java.util.stream.Collectors.*',
      },
      filteredTypes = { 'com.sun.*', 'io.micrometer.shaded.*', 'java.awt.*', 'jdk.*', 'sun.*', 'org.graalvm.*' },
      importOrder = vim.deepcopy(require('java-tools.java.imports').DEFAULT_ORDER),
    },
    sources = { organizeImports = { starThreshold = 99, staticStarThreshold = 99 } },
    codeGeneration = {
      toString = { template = '${object.className}{${member.name()}=${member.value}, ${otherMembers}}' },
      hashCodeEquals = { useJava7Objects = true, useInstanceof = true },
      useBlocks = true,
      generateComments = false,
      insertionLocation = 'afterCursor',
      addFinalForNewDeclaration = 'none',
    },
    edit = { validateAllOpenBuffersOnChanges = true, smartSemicolonDetection = { enabled = true } },
    errors = { incompleteClasspath = { severity = 'warning' } },
    project = { referencedLibraries = { 'lib/**/*.jar' } },
    server = { launchMode = 'Standard' },
    jdt = {
      ls = {
        lombokSupport = { enabled = config.jdtls.lombok },
        protobufSupport = { enabled = config.jdtls.protobuf ~= 'skip' },
      },
    },
    telemetry = { enabled = false },
  }

  -- A project with both a pom.xml and a Gradle build (spring-petclinic has both) gets
  -- one import, not two that fight. The build with a wrapper wins, Maven on a tie.
  -- `jdtls.build` in the config picks it by hand.
  local both = util.exists(vim.fs.joinpath(root, 'pom.xml'))
    and (util.exists(vim.fs.joinpath(root, 'build.gradle')) or util.exists(vim.fs.joinpath(root, 'build.gradle.kts')))

  if both then
    local build = config.jdtls.build

    if not build then
      local mvnw = util.exists(vim.fs.joinpath(root, 'mvnw'))
      local gradlew = util.exists(vim.fs.joinpath(root, 'gradlew'))
      build = (gradlew and not mvnw) and 'gradle' or 'maven'
    end

    java.import.maven.enabled = build == 'maven'
    java.import.gradle.enabled = build == 'gradle'
  end

  require('java-tools.core.tools').each('settings', function(_, fn)
    fn(java, root)
  end)

  java = vim.tbl_deep_extend('force', java, config.jdtls.settings.java or config.jdtls.settings)

  -- Last, so no setting can turn the build back on for a project the user didn't trust.
  if not require('java-tools.core.trust').trusted(root) then
    require('java-tools.core.trust').lock(java)
  end

  return java
end

---Jars every tool wants jdtls to load.
---@return string[]
function M.bundles()
  local jars = {}
  local seen = {}

  -- A jar jdtls already ships (the test runner brings org.objectweb.asm) makes jdtls try
  -- to refresh its own core bundle, and then it drops every extension. Skip those.
  local home = require('java-tools.core.install').path('jdtls')
  local shipped = {}

  if home then
    for name in vim.fs.dir(vim.fs.joinpath(home, 'plugins')) do
      shipped[name] = true
    end
  end

  require('java-tools.core.tools').each('bundles', function(_, fn)
    for _, jar in ipairs(fn() or {}) do
      if not seen[jar] and not shipped[vim.fs.basename(jar)] then
        seen[jar] = true
        table.insert(jars, jar)
      end
    end
  end)

  return jars
end

M.extended_capabilities = {
  classFileContentsSupport = true,
  generateToStringPromptSupport = true,
  hashCodeEqualsPromptSupport = true,
  advancedExtractRefactoringSupport = true,
  advancedOrganizeImportsSupport = true,
  generateConstructorsPromptSupport = true,
  generateDelegateMethodsPromptSupport = true,
  moveRefactoringSupport = true,
  overrideMethodsPromptSupport = true,
  executeClientCommandSupport = true,
  actionableRuntimeNotificationSupport = true,
  -- Standard $/progress instead of jdtls' own report, so fidget and status lines show it.
  progressReportProvider = false,
  shouldLanguageServerExitOnShutdown = true,
  advancedGenerateAccessorsSupport = true,
  advancedUpgradeGradleSupport = true,
  advancedIntroduceParameterRefactoringSupport = true,
  resolveAdditionalTextEditsSupport = true,
  clientHoverProvider = true,
  clientDocumentSymbolProvider = true,
  gradleChecksumWrapperPromptSupport = true,
  extractInterfaceSupport = true,
  inferSelectionSupport = {
    'extractMethod',
    'extractVariable',
    'extractConstant',
    'extractVariableAllOccurrence',
    'extractField',
    'extractInterface',
  },
}

return M
