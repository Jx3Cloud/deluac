---@mod java-tools.tools.logging.check SLF4J checks and their fixes
---
---@brief [[
---Runs the checks over a Java buffer and answers as diagnostics and quick fixes through the
---in-process server, see |java-tools.java.hints|. The rules live beside this file, each answering
---with problems in file offsets, and each judged by what the project has: nothing is said without
---SLF4J, and the fluent API is only suggested from SLF4J 2.
---
---A buffer with nothing to do with logging costs a few searches of its text. The rest reads the
---tokens and the file object the other Java providers share, and each rule looks at its own
---words first and leaves the file alone when they are not in it.
---
---`fix_all` takes the fixes that are safe together as one edit, a logger field or an import
---two fixes both need once.
---@brief ]]

local facts = require('java-tools.tools.logging.facts')

local RULES = { 'message', 'expensive', 'declarations', 'facade', 'print' }
local NEEDS_SLF4J = { message = true, expensive = true, declarations = true }
local MARKS = {
  'org.slf4j',
  '@Slf4j',
  'System.out',
  'System.err',
  'printStackTrace',
  'java.util.logging',
  'log4j',
  'logback',
  'commons.logging',
}

---Whether a text could have anything to check, from a search of the text alone.
---@param text string
---@return boolean
local function relevant(text)
  for _, mark in ipairs(MARKS) do
    if text:find(mark, 1, true) then
      return true
    end
  end

  return false
end

return require('java-tools.java.hints').new {
  source = 'logging',
  title = 'Fix the logging of this file',

  key = function(ctx)
    return require('java-tools.core.project').get(ctx.root).stamp
  end,

  collect = function(ctx)
    local out = {}
    local project_facts = facts.of(ctx.root)

    if not (project_facts.has_slf4j and relevant(ctx.text)) then
      return out
    end

    local file = require('java-tools.tools.concurrency.analysis').new(ctx)
    local slf4j = ctx.text:find('org.slf4j', 1, true) or ctx.text:find('@Slf4j', 1, true)

    file.facts = project_facts

    for _, name in ipairs(RULES) do
      if slf4j or not NEEDS_SLF4J[name] then
        for _, p in ipairs(require('java-tools.tools.logging.check.' .. name).check(file)) do
          if p.fix then
            p.fix.bulk = p.fix.bulk == true
          end

          out[#out + 1] = p
        end
      end
    end

    return out
  end,
}
