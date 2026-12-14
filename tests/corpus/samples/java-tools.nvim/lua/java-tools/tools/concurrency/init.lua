---@mod java-tools.tools.concurrency modern asynchronous Java
---
---@brief [[
---Virtual threads, structured concurrency, scoped values, CompletableFuture,
---executors, Spring `@Async` and blocking calls in Reactor chains, judged by the Java
---version of the project. Preview and final APIs differ per release, so every message
---says which it is, with the JEP.
---
---Diagnostics, most with a quick fix:
---  - structured concurrency or scoped values without --enable-preview in the build
---    (compiler, Surefire and Failsafe, Gradle compile, test and run tasks)
---  - ShutdownOnFailure and ShutdownOnSuccess on Java 25, where `open(Joiner)` replaced them
---  - a subtask read before join(), a scope that never joins or is never closed
---  - a pool of virtual threads, an executor that is never closed
---  - synchronized around a blocking call on Java 21 to 23, where it pins
---  - a ThreadLocal set and removed around a call, where a ScopedValue fits
---  - CompletableFuture results dropped, get() and join() inside callbacks, supplyAsync
---    without an executor in a Spring project
---  - @Async on private methods, from its own class, with a bad return type or without
---    @EnableAsync, and spring.threads.virtual.enabled when Boot 3.2 and Java 21 allow it
---  - block(), Thread.sleep and JDBC or JPA calls inside Mono and Flux operators
---
---Hover on the APIs, completion of the Joiner factories, and the live templates
---`scope`, `vtexec`, `scopedv` and `cfall`.
---
---Run and test start with --enable-preview when the build compiles with it.
---
---Actions:
---  `:Java concurrency threads [pid] [float]`  threads of a running JVM, virtual ones too
---  `:Java concurrency info`                   what the project's Java has
---@brief ]]

local function provider()
  return require('java-tools.tools.concurrency.provider')
end

local M = {
  desc = 'Virtual threads, structured concurrency, CompletableFuture, @Async and Reactor checks',
}

M.server = {
  filetypes = { 'java' },
  trigger_characters = { '.' },
  completion = function(ctx)
    return provider().completion(ctx)
  end,
  hover = function(ctx)
    return provider().hover(ctx)
  end,
  diagnostics = function(ctx)
    return provider().diagnostics(ctx)
  end,
  code_actions = function(ctx, range)
    return provider().code_actions(ctx, range)
  end,
}

---Dumps the threads and shows them.
---@param root string
---@param pid integer
---@param float boolean
local function dump(root, pid, float)
  local threads = require('java-tools.tools.concurrency.threads')

  threads.dump(root, pid, function(result, err)
    if not result then
      require('java-tools.core.util').error(err or 'Could not dump the threads')
      return
    end

    threads.show(result, {
      float = float,
      refresh = function()
        vim.cmd('close')
        dump(root, pid, float)
      end,
    })
  end)
end

M.actions = {
  threads = {
    desc = 'Threads of a running JVM, virtual threads and scopes included',
    impl = function(args)
      local root = require('java-tools.core.project').root_of(0)
      local float = vim.list_contains(args, 'float')
      local pid = tonumber(vim.tbl_filter(function(a)
        return tonumber(a) ~= nil
      end, args)[1])

      require('java-tools.core.async').run(function()
        pid = require('java-tools.core.jvms').pick(root, 'JVM to dump', pid)

        if not pid then
          return
        end

        dump(root, pid, float)
      end)
    end,
    complete = function()
      return { 'float' }
    end,
  },
  info = {
    desc = 'What the project Java has for concurrency',
    impl = function()
      local facts = require('java-tools.tools.concurrency.facts')
      local root = require('java-tools.core.project').root_of(0)
      local project = require('java-tools.core.project').get(root)
      local major = require('java-tools.core.version').java(project.java_version)
      local preview = require('java-tools.tools.concurrency.preview').state(project)
      local yes = function(v)
        return v and 'yes' or 'no'
      end

      require('java-tools.core.util').scratch('java-tools://concurrency', {
        '# Concurrency on Java ' .. tostring(major or '?'),
        '',
        'Virtual threads:        ' .. facts.label(facts.virtual_threads(major)) .. ' (JEP 444)',
        'Structured concurrency: '
          .. facts.label(facts.structured(major))
          .. (major and major >= 21 and (' (JEP %d)'):format(facts.structured_jep(major)) or ''),
        'Scoped values:          ' .. facts.label(facts.scoped_values(major)) .. ' (JEP 506)',
        'synchronized pins:      ' .. yes(facts.pins_on_synchronized(major)) .. ' (JEP 491)',
        '',
        'Build enables preview for the compiler: ' .. yes(preview.compile),
        'Build enables preview for tests and runs: ' .. yes(preview.run),
      }, { filetype = 'markdown' })
    end,
  },
}

M.keys = {
  { 'Ct', 'threads' },
  { 'Ci', 'info' },
}

return M
