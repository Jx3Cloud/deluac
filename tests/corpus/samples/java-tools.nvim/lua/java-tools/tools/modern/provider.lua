---@mod java-tools.tools.modern.provider modern Java hints and fixes
---
---@brief [[
---Runs the rules over a buffer and answers as hints and quick fixes. The rules live in
---`rules/`, each answering with problems in file offsets, and each judged by the Java
---version of the project, so nothing newer than the project compiles is suggested.
---
---Results are cached per buffer for a change of the text, the build files and the
---project index, and dropped when the buffer goes away, see |java-tools.java.hints|.
---
---`fix_all` collects the fixes that are safe everywhere, skips any that overlaps one it
---already took and gives them as one edit, for the code action and `:Java modern file`.
---@brief ]]

local analysis = require('java-tools.tools.concurrency.analysis')

local RULES = {
  'instanceof',
  'switch',
  'patterns',
  'records',
  'textblock',
  'var',
  'sealed',
  'small',
  'literals',
  'sequenced',
  'clamp',
  'unnamed',
  'time',
  'calendar',
  'formatter',
}

---Whether the `var` hint is turned on in the config.
---@return boolean
local function var_enabled()
  return require('java-tools.config.internal').tool('modern').var == true
end

return require('java-tools.java.hints').new {
  source = 'modern',
  title = 'Modernize this file',

  key = function(ctx)
    local index = require('java-tools.java.index')
    local generation = index.is_built(ctx.root) and index.get(ctx.root).generation or 0
    local stamp = require('java-tools.core.project').get(ctx.root).stamp

    return ('%s:%d:%s'):format(stamp, generation, tostring(var_enabled()))
  end,

  collect = function(ctx)
    local file = analysis.new(ctx)

    file.preview = require('java-tools.tools.concurrency.preview').enabled(ctx.root)
    file.var = var_enabled()

    local out = {}

    for _, name in ipairs(RULES) do
      for _, p in ipairs(require('java-tools.tools.modern.rules.' .. name).check(file)) do
        if p.fix then
          p.fix.bulk = p.fix.bulk ~= false
        end

        out[#out + 1] = p
      end
    end

    return out
  end,
}
