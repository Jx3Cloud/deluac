---@mod java-tools.tools.logging.java.threads MDC across threads
---
---@brief [[
---Source of what carries the MDC to another thread: `MdcWrapper`, which wraps a Runnable,
---a Callable or a Supplier so it runs with a copy of the MDC of the thread that made it and
---leaves the worker's own MDC as it found it; `MdcTaskDecorator`, which does that for every task
---of a `ThreadPoolTaskExecutor`; and `AsyncConfig`, an executor for `@Async` that uses the
---decorator.
---@brief ]]

local blocks = require('java-tools.tools.generate.templates.lines')

local M = {}

---One wrapper method of `MdcWrapper`.
---@param generic string `<T> ` or empty
---@param type string The wrapped type, like `Callable<V>`
---@param name string
---@param call string The statement that runs the task
---@param returns boolean
---@return string[]
local function wrap(generic, type, name, call, returns)
  return {
    ('public static %s%s %s(%s task) {'):format(generic, type, name, type),
    '    Map<String, String> context = MDC.getCopyOfContextMap();',
    '',
    '    return () -> {',
    '        Map<String, String> previous = swap(context);',
    '',
    '        try {',
    '            ' .. (returns and 'return ' or '') .. call .. ';',
    '        } finally {',
    '            swap(previous);',
    '        }',
    '    };',
    '}',
  }
end

---`MdcWrapper`.
---@param o java-tools.generate.Opts
---@return string[]
function M.wrapper(o)
  local lines = blocks.header(o, {
    'java.util.Map',
    'java.util.concurrent.Callable',
    'java.util.concurrent.CompletableFuture',
    'java.util.concurrent.Executor',
    'java.util.function.Supplier',
    'org.slf4j.MDC',
  })

  local inner = { 'private ' .. o.cls .. '() {', '}', '' }
  local methods = {
    wrap('', 'Runnable', 'runnable', 'task.run()', false),
    wrap('<V> ', 'Callable<V>', 'callable', 'task.call()', true),
    wrap('<T> ', 'Supplier<T>', 'supplier', 'task.get()', true),
  }

  for _, m in ipairs(methods) do
    vim.list_extend(inner, m)
    table.insert(inner, '')
  end

  vim.list_extend(inner, {
    'public static <T> CompletableFuture<T> supplyAsync(Supplier<T> task, Executor executor) {',
    '    return CompletableFuture.supplyAsync(supplier(task), executor);',
    '}',
    '',
    'public static CompletableFuture<Void> runAsync(Runnable task, Executor executor) {',
    '    return CompletableFuture.runAsync(runnable(task), executor);',
    '}',
    '',
    'private static Map<String, String> swap(Map<String, String> context) {',
    '    Map<String, String> previous = MDC.getCopyOfContextMap();',
    '',
    '    if (context == null) {',
    '        MDC.clear();',
    '    } else {',
    '        MDC.setContextMap(context);',
    '    }',
    '',
    '    return previous;',
    '}',
  })

  return blocks.body(lines, 'public final class ' .. o.cls, inner)
end

---`MdcTaskDecorator`.
---@param o java-tools.generate.Opts
---@param wrapper string Class that wraps a Runnable.
---@return string[]
function M.decorator(o, wrapper)
  local lines = blocks.header(o, { 'org.springframework.core.task.TaskDecorator' })

  return blocks.body(lines, 'public class ' .. o.cls .. ' implements TaskDecorator', {
    '@Override',
    'public Runnable decorate(Runnable runnable) {',
    '    return ' .. wrapper .. '.runnable(runnable);',
    '}',
  })
end

---`AsyncConfig`.
---@param o java-tools.generate.Opts
---@param decorator string Class of the task decorator.
---@return string[]
function M.executor(o, decorator)
  local lines = blocks.header(o, {
    'org.springframework.context.annotation.Bean',
    'org.springframework.context.annotation.Configuration',
    'org.springframework.scheduling.annotation.EnableAsync',
    'org.springframework.scheduling.concurrent.ThreadPoolTaskExecutor',
  })

  vim.list_extend(lines, { '@Configuration', '@EnableAsync' })

  return blocks.body(lines, 'public class ' .. o.cls, {
    '@Bean(name = "taskExecutor")',
    'public ThreadPoolTaskExecutor taskExecutor() {',
    '    ThreadPoolTaskExecutor executor = new ThreadPoolTaskExecutor();',
    '',
    '    executor.setCorePoolSize(4);',
    '    executor.setMaxPoolSize(16);',
    '    executor.setQueueCapacity(500);',
    '    executor.setThreadNamePrefix("async-");',
    '    executor.setTaskDecorator(new ' .. decorator .. '());',
    '',
    '    return executor;',
    '}',
  })
end

return M
