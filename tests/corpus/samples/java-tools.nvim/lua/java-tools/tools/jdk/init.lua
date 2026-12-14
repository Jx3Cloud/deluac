---@mod java-tools.tools.jdk JDKs
---
---@brief [[
---Lists your JDKs, sets the Java version of a project and installs missing ones.
---
---  `:Java jdk list`             installed JDKs (SDKMAN, /usr/lib/jvm, ~/.jdks, ...)
---  `:Java jdk set {version}?`   set the project's Java version. It writes
---                               <java.version> or maven.compiler.release in pom.xml, or
---                               the toolchain in build.gradle, then reimports. A missing
---                               JDK is installed first.
---  `:Java jdk install {version}`  install a JDK: with SDKMAN you pick the vendor,
---                               without it Eclipse Temurin goes to ~/.jdks
---
---jdtls builds each project with the JDK that matches its version, from the JDKs
---found on your machine.
---@brief ]]

local M = {
  desc = 'List, switch and install JDKs with SDKMAN or Adoptium',
}

local function impl()
  return require('java-tools.tools.jdk.impl')
end

---Java versions to offer, newest release first.
---@return string[]
local function versions()
  return vim.tbl_map(tostring, impl().majors())
end

M.actions = {
  list = {
    desc = 'Installed JDKs',
    impl = function()
      impl().list()
    end,
  },
  set = {
    desc = "Set the project's Java version",
    impl = function(args)
      impl().set(args[1])
    end,
    complete = function()
      return versions()
    end,
  },
  install = {
    desc = 'Install a JDK',
    impl = function(args)
      local major = tonumber(args[1] or '')

      if major then
        impl().install(major)
        return
      end

      vim.ui.select(versions(), { prompt = 'Install Java' }, function(v)
        if v then
          impl().install(tonumber(v))
        end
      end)
    end,
    complete = function()
      return versions()
    end,
  },
}

M.keys = {
  { 'kl', 'list' },
  { 'ks', 'set' },
  { 'ki', 'install' },
}

function M.health()
  local h = vim.health

  if require('java-tools.tools.jdk.impl').has_sdkman() then
    h.ok('SDKMAN found. :Java jdk install uses it.')
  else
    h.info('SDKMAN not found. :Java jdk install downloads Eclipse Temurin to ~/.jdks.')
  end
end

return M
