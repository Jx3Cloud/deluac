---@mod java-tools.tools.xml XML files of Java projects
---
---@brief [[
---Starts LemMinX, the XML server VS Code uses, for XML files inside Java builds:
---pom.xml, persistence.xml, Spring XML, logback and any file with a schema.
---You get element and attribute completion that knows where you are, docs from
---the schema on hover, validation, formatting and folding.
---
---It installs on the first XML file of a Java project and starts lazily. When the
---Spring Boot tools are installed, their LemMinX extension adds Spring XML support.
---
---Our own tools add the rest on top through the `java-tools` server: Maven Central
---coordinates in pom.xml, logback pattern words and so on.
---
---LemMinX itself never downloads schemas, since an XML file could name any host. The ones for
---pom.xml, settings.xml and persistence.xml are fetched once from their own hosts and kept
---as local files, see |java-tools.tools.xml.schemas|. A schema you add with `schemas` must be
---a local file path to be found.
---
---Options (`tools.xml`):
---  `schemas`  extra file associations, `{ { pattern = '**/my.xml', systemId = 'https://...xsd' } }`
---@brief ]]

local M = {
  desc = 'XML completion, validation and docs through LemMinX',
}

M.NAME = 'lemminx'

local enabled = false

local function start()
  if enabled then
    return
  end

  enabled = true

  local config = require('java-tools.config.internal')
  local install = require('java-tools.core.install')
  local opts = config.tool('xml')

  install.with('lemminx', function(dir)
    if not dir then
      return
    end

    local java = require('java-tools.core.runtimes').server_java()

    if not java then
      return
    end

    local cp = { vim.fs.joinpath(dir, 'lemminx.jar') }
    local spring = install.path('spring_boot')

    if spring then
      vim.list_extend(cp, vim.fn.glob(vim.fs.joinpath(spring, 'extension', 'jars', 'xml-ls-extension.jar'), true, true))
    end

    local util = require('java-tools.core.util')
    local associations = {
      { pattern = '**/pom.xml', systemId = 'https://maven.apache.org/xsd/maven-4.0.0.xsd' },
      { pattern = '**/settings.xml', systemId = 'https://maven.apache.org/xsd/settings-1.2.0.xsd' },
      { pattern = '**/persistence.xml', systemId = 'https://jakarta.ee/xml/ns/persistence/persistence_3_0.xsd' },
    }
    vim.list_extend(associations, opts.schemas or {})

    -- LemMinX downloads nothing: the schemas it needs for these files are local, see `schemas`.
    require('java-tools.tools.xml.schemas').ensure(function(catalog)
      vim.lsp.config(M.NAME, {
        cmd = require('java-tools.core.guard').wrap {
          java,
          '-XX:+UseSerialGC',
          '-Xmx256m',
          '-cp',
          table.concat(cp, util.sep),
          'org.eclipse.lemminx.XMLServerLauncher',
        },
        filetypes = { 'xml', 'xsd', 'xsl', 'xslt' },
        root_dir = function(buf, on_dir)
          local path = vim.api.nvim_buf_get_name(buf)

          if path ~= '' and not path:match('^%a+://') then
            on_dir(require('java-tools.core.jdtls').root(path))
          end
        end,
        init_options = {
          settings = {
            xml = {
              catalogs = catalog and { catalog } or {},
              fileAssociations = associations,
              downloadExternalResources = { enabled = false },
              validation = { enabled = true, schema = { enabled = 'always' }, noGrammar = 'ignore' },
              completion = { autoCloseTags = true },
              format = { enabled = true, splitAttributes = 'preserve', preserveEmptyContent = true },
              symbols = { enabled = true },
              codeLens = { enabled = true },
            },
          },
        },
        settings = { xml = { fileAssociations = associations } },
      })
      vim.lsp.enable(M.NAME)
    end)
  end)
end

M.setup = function()
  vim.api.nvim_create_autocmd('FileType', {
    group = vim.api.nvim_create_augroup('java-tools.xml', { clear = true }),
    pattern = { 'xml', 'xsd' },
    callback = function(args)
      local path = vim.api.nvim_buf_get_name(args.buf)

      if path == '' or path:match('^%a+://') then
        return
      end

      if vim.fs.root(path, { 'pom.xml', 'build.gradle', 'build.gradle.kts', 'mvnw', 'gradlew' }) then
        start()
      end
    end,
  })

  -- A pom.xml already open when the plugin loaded.
  if vim.bo.filetype == 'xml' then
    vim.api.nvim_exec_autocmds('FileType', { group = 'java-tools.xml', buffer = 0, modeline = false })
  end
end

M.health = function()
  local path = require('java-tools.core.install').path('lemminx')

  if path then
    vim.health.ok('LemMinX at ' .. path)
  else
    vim.health.info('LemMinX installs on the first XML file of a Java project')
  end
end

return M
