---@mod java-tools.tools.modern modern Java idioms
---
---@brief [[
---Suggests the idioms the project's Java version has, each with a quick fix that
---produces code that compiles. Only what the version supports is suggested, and preview
---features only when the build enables preview. Everything is a hint, so it never
---competes with real problems, and it stays quiet when a rewrite is not provably safe.
---
---  - pattern matching for instanceof, in `if`, after an early return and in `equals`
---    (Java 16)
---  - switch statements that assign one variable or return as switch expressions (14),
---    `instanceof` chains as switches over patterns (21) and record patterns (21)
---  - data classes as records, plain or Lombok `@Value`, never entities or Spring beans (16)
---  - string concatenation of three or more lines as a text block (15)
---  - `var` for locals whose type is obvious (10), off unless `tools.modern.var = true`
---  - interfaces and abstract classes with every implementation in the file, switched
---    over by case, as sealed hierarchies (17)
---  - `isBlank` (11), `List.of` and `Map.of` for literals (9), `Stream.toList()` for a list
---    nobody changes (16), `Optional.isEmpty()` (11), `Locale.of` (19)
---  - `getFirst`, `getLast`, `removeFirst` and `removeLast` for lists (21)
---  - `Math.clamp` for a `max` around a `min` (21)
---  - `_` for a catch or lambda parameter nobody uses (22, or 21 with preview)
---  - legacy dates as java.time (8), only where the behaviour stays the same: `new Date().getTime()`
---    as `System.currentTimeMillis()`, a local `Date` that is only read or compared as an
---    `Instant`, a local `Calendar` that is only read as a `LocalDate` or `LocalDateTime`, and
---    a `SimpleDateFormat` that only formats as a thread safe `DateTimeFormatter`. Anything
---    that reaches a method, a field, a lambda or `java.sql` stays as it is
---
---The code action "Modernize this file" applies every fix that is safe everywhere. Records,
---sealed hierarchies, `var` and the java.time rewrites of locals are left out of it, because
---they change more than a line, and so are the list methods, which throw another exception on
---an empty list.
---
---Config:
---  `tools.modern.var = true`  suggest `var`
---
---Actions:
---  `:Java modern file`  apply every safe fix in the buffer
---@brief ]]

local M = {
  desc = 'Modern Java idioms for your Java version: patterns, switch expressions, records, text blocks',
}

local function provider()
  return require('java-tools.tools.modern.provider')
end

M.server = {
  filetypes = { 'java' },
  diagnostics = function(ctx)
    return provider().diagnostics(ctx)
  end,
  code_actions = function(ctx, range)
    return provider().code_actions(ctx, range)
  end,
}

M.actions = {
  file = {
    desc = 'Apply every safe modernization in this file',
    impl = function()
      local util = require('java-tools.core.util')
      local ctx = require('java-tools.core.server.context').of(vim.uri_from_bufnr(0))
      local fix = ctx and provider().fix_all(ctx)

      if not fix then
        util.notify('Nothing to modernize in this file')
        return
      end

      vim.lsp.util.apply_workspace_edit(fix.edit, 'utf-16')
      util.notify(('Modernized %d place%s'):format(fix.count, fix.count == 1 and '' or 's'))
    end,
  },
}

M.keys = {
  { 'yf', 'file' },
}

return M
