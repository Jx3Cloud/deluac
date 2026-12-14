---@mod java-tools.tools.format formatting
---
---@brief [[
---Formatting with jdtls' Eclipse formatter.
---
---  `:Java format`         format the buffer, or the selected lines
---  `:Java format style`   pick a code style file (Eclipse formatter XML or a .idea
---                         code style XML) for this project
---  `:Java format onSave`  toggle format on save for this session
---
---Options, under `tools.format`:
--->lua
---  vim.g.java_tools = {
---    tools = {
---      format = {
---        on_save = false,          -- format Java buffers when writing them
---        organize_imports = false, -- organize imports when writing them
---        style = nil,              -- path or URL of a formatter XML for every project
---        profile = nil,            -- profile name inside that file
---      },
---    },
---  }
---<
---
---Without `style`, a project uses the first of these that exists:
---`.settings/org.eclipse.jdt.core.prefs` is read by jdtls itself, then
---`eclipse-formatter.xml`, `.java-format.xml` and `.idea/codeStyles/Project.xml`
---at the project root. The style picked with `:Java format style` is remembered
---per project.
---
---A project with a .idea folder formats in that IDE's default style, and its import
---order and `*` thresholds follow, see |java-tools.tools.format.idea|.
---Code style files from .idea are converted to Eclipse settings for what both have:
---indent size, tabs, line length and blank lines. Everything else keeps Eclipse's
---default.
---@brief ]]

local config = require('java-tools.config.internal')

local M = {
  desc = 'Format with jdtls, format on save, Eclipse and .idea code styles',
}

local function opts()
  return config.tool('format')
end

local function impl()
  return require('java-tools.tools.format.impl')
end

M.actions = {
  buffer = {
    desc = 'Format the buffer or the selected lines',
    impl = function(_, o)
      local range

      if o and o.range == 2 then
        range = { start = { o.line1, 0 }, ['end'] = { o.line2, 2 ^ 31 - 1 } }
      end

      vim.lsp.buf.format { name = 'jdtls', range = range, async = true }
    end,
  },
  style = {
    desc = 'Use an Eclipse or .idea code style file for this project',
    impl = function(args)
      impl().pick_style(args[1], args[2])
    end,
    complete = function()
      return vim.fn.getcompletion('', 'file')
    end,
  },
  onSave = {
    desc = 'Toggle format on save',
    impl = function()
      local o = opts()
      o.on_save = not o.on_save
      require('java-tools.core.util').notify('Format on save ' .. (o.on_save and 'on' or 'off'))
    end,
  },
}

M.keys = {
  { 'ff', 'buffer', mode = { 'n', 'x' } },
  { 'fs', 'style' },
  { 'fo', 'onSave' },
}

---Points jdtls at the code style of the project, and its import layout.
function M.settings(java, root)
  local url, profile = impl().style_for(root)

  if url then
    java.format = java.format or {}
    java.format.settings = { url = url, profile = profile }
  end

  local imports = impl().imports_for(root)

  if imports then
    java.completion = java.completion or {}
    java.completion.importOrder = imports.order
    java.sources = java.sources or {}
    java.sources.organizeImports = { starThreshold = imports.star, staticStarThreshold = imports.static_star }
  end
end

function M.setup()
  vim.api.nvim_create_autocmd('BufWritePre', {
    group = vim.api.nvim_create_augroup('java-tools.format', { clear = true }),
    pattern = '*.java',
    callback = function(args)
      local o = opts()

      if not (o.on_save or o.organize_imports) then
        return
      end

      impl().on_save(args.buf, o.organize_imports, o.on_save)
    end,
  })
end

return M
