---@mod java-tools.tools.ui decorations on and off
---
---@brief [[
---One switch for what the plugin and its servers draw inside Java buffers. Code lenses
---(`▶ Run  Debug  1 reference`, from jdtls, the plugin and the Spring Boot server) sit at the end
---of their line in a dim text and never push the code down. Inlay hints are the LSP ones. Inline
---hints are the end-of-line text of the plugin's HINT diagnostics, which stay in the signs, the
---float and the quickfix list when the text is gone.
---
---The config sets the start, `ui = { lenses = true, inlay_hints = true, inline_hints = true }`,
---and the actions change it for the session, in every Java buffer and in those opened later.
---Restyle the text with the `JavaToolsLens` highlight group, linked to `LspCodeLens`.
---
---Actions, keys under the prefix. A kind takes `on` or `off`, and toggles without one:
---  `:Java ui toggle`   v v  all off when any is on, else all on
---  `:Java ui on`            all on
---  `:Java ui off`           all off
---  `:Java ui lenses`   v l  code lenses
---  `:Java ui hints`    v h  inlay hints
---  `:Java ui inline`   v i  end-of-line text of HINT diagnostics
---@brief ]]

local decor = require('java-tools.core.decor')
local util = require('java-tools.core.util')

local LABELS = { lenses = 'Code lenses', inlay_hints = 'Inlay hints', inline_hints = 'Inline hints' }

---@param kind java-tools.decor.Kind
---@return fun(args: string[])
local function kind_action(kind)
  return function(args)
    local arg = args[1]

    if arg == 'on' or arg == 'off' then
      decor.set(kind, arg == 'on')
    else
      decor.toggle(kind)
    end

    util.notify(('%s %s'):format(LABELS[kind], decor.is(kind) and 'on' or 'off'))
  end
end

local function on_off()
  return { 'on', 'off' }
end

---@param on? boolean
---@return fun()
local function all_action(on)
  return function()
    util.notify(('Decorations %s'):format(decor.all(on) and 'on' or 'off'))
  end
end

local M = {
  desc = 'Switch code lenses, inlay hints and inline hints',
}

M.actions = {
  toggle = { desc = 'Switch every decoration off, or on', impl = all_action() },
  on = { desc = 'Switch every decoration on', impl = all_action(true) },
  off = { desc = 'Switch every decoration off', impl = all_action(false) },
  lenses = { desc = 'Switch code lenses', impl = kind_action('lenses'), complete = on_off },
  hints = { desc = 'Switch inlay hints', impl = kind_action('inlay_hints'), complete = on_off },
  inline = { desc = 'Switch inline text of hint diagnostics', impl = kind_action('inline_hints'), complete = on_off },
}

M.default = 'toggle'

M.keys = {
  { 'vv', 'toggle' },
  { 'vl', 'lenses' },
  { 'vh', 'hints' },
  { 'vi', 'inline' },
}

function M.setup()
  decor.setup()
  require('java-tools.core.lens').setup()
end

return M
