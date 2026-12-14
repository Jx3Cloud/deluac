---@mod java-tools.tools.concurrency.rules.spring Spring @Async and virtual threads
---
---@brief [[
---Checks for `@Async` and for virtual threads in Spring Boot:
---
---  @Async on a private or final method. The proxy cannot intercept it, so it runs on the
---  caller's thread.
---  @Async method called from its own class. Calls through `this` skip the proxy.
---  @Async return types other than void and Future. Spring throws
---  IllegalArgumentException when it builds the invocation.
---  @Async without @EnableAsync anywhere in the project.
---  spring.threads.virtual.enabled, offered when the project is on Spring Boot 3.2 or
---  later and Java 21 or later (JEP 444).
---@brief ]]

local analysis = require('java-tools.tools.concurrency.analysis')
local scanner = require('java-tools.java.scanner')
local settings = require('java-tools.tools.concurrency.settings')
local util = require('java-tools.core.util')

local ERROR, WARN, HINT = analysis.ERROR, analysis.WARN, analysis.HINT

local M = {}

local ENABLE_ASYNC = 'org.springframework.scheduling.annotation.EnableAsync'

---What the project's classes say about @EnableAsync and where a configuration class is.
---@param root string
---@return { enabled: boolean, app?: { path: string, at: integer, indent: string } }
local function async_facts(root)
  return require('java-tools.tools.spring.security.project').fold(root, 'enable-async', {
    init = function()
      return { enabled = false }
    end,
    read = function(text, path)
      local enabled = text:find('@EnableAsync', 1, true) ~= nil
      local at = text:find('@SpringBootApplication', 1, true)
      local app

      if at then
        local line_start = text:sub(1, at - 1):match('.*\n()') or 1
        app = { path = path, at = line_start, indent = text:sub(line_start, at - 1):match('^[ \t]*') }
      end

      return (enabled or app) and { enabled = enabled, app = app } or nil
    end,
    merge = function(acc, found)
      acc.enabled = acc.enabled or found.enabled
      acc.app = acc.app or found.app
    end,
  })
end

---The edits that put @EnableAsync on the application class, imports included.
---@param app { path: string, at: integer, indent: string }
---@return table[]
local function enable_async_edits(app)
  local text = util.file_text(app.path) or ''
  local edits = { { path = app.path, s = app.at, e = app.at, text = app.indent .. '@EnableAsync\n' } }
  local starts = scanner.line_starts(text)

  for _, e in ipairs(require('java-tools.java.imports').edits(vim.split(text, '\n'), { ENABLE_ASYNC })) do
    local at = starts[e.range.start.line + 1] or (#text + 1)
    edits[#edits + 1] = { path = app.path, s = at, e = at, text = e.newText }
  end

  return edits
end

---Index of the token that is `name` as the modifier of the method declared at `row`.
---@param f java-tools.concurrency.File
---@param method java-tools.java.Method
---@param modifier string
---@return integer|nil
local function modifier_token(f, method, modifier)
  local name_at = scanner.offset(f.starts, method.row, method.col)

  for k, t in ipairs(f.toks) do
    if t.s >= name_at then
      return nil
    elseif t.v == modifier and t.t == 'ident' and t.s > (method.annotations[1] and method.annotations[1].s or 0) then
      return k
    end
  end
end

---An edit that removes the modifier token and the space after it.
---@param f java-tools.concurrency.File
---@param k integer
---@return table
local function drop_modifier(f, k)
  local e = f.toks[k].e + 1

  return { s = f.toks[k].s, e = e + #f.text:sub(e):match('^[ \t]*'), text = '' }
end

---@param method java-tools.java.Method
---@return java-tools.java.Annotation|nil
local function async_annotation(method)
  return scanner.find(method.annotations, 'Async')
end

---A problem from an annotation's offsets.
---@param ann java-tools.java.Annotation
---@param severity integer
---@param code string
---@param message string
---@param fix? table
---@return table
local function at_annotation(ann, severity, code, message, fix)
  return { s = ann.s, e = ann.e, severity = severity, code = code, message = message, fix = fix }
end

---@param f java-tools.concurrency.File
---@param out table[]
local function proxy_limits(f, out)
  for _, entry in ipairs(f:methods()) do
    local m, ann = entry.method, async_annotation(entry.method)

    if ann and m.modifiers.private then
      local k = modifier_token(f, m, 'private')

      out[#out + 1] = at_annotation(
        ann,
        WARN,
        'async-private',
        (
          '@Async does nothing on the private method %s: the proxy cannot intercept it, so it runs on the caller '
          .. 'thread.'
        ):format(m.name),
        k and { title = 'Make the method public', edits = { f:replace(k, k, 'public') } } or nil
      )
    elseif ann and m.modifiers.final then
      local k = modifier_token(f, m, 'final')

      out[#out + 1] = at_annotation(
        ann,
        WARN,
        'async-final',
        ('@Async does nothing on the final method %s: a class-based proxy cannot override it.'):format(m.name),
        k and { title = 'Remove final', edits = { drop_modifier(f, k) } } or nil
      )
    elseif ann and m.modifiers.static then
      out[#out + 1] = at_annotation(
        ann,
        WARN,
        'async-static',
        ('@Async does nothing on the static method %s: Spring proxies instances.'):format(m.name)
      )
    end
  end
end

---Whether token `i` calls the method `name` of the current class: `name(` or `this.name(`.
---@param f java-tools.concurrency.File
---@param i integer
---@param name string
---@param declared integer offset of the method's own name
---@return boolean
local function calls_own(f, i, name, declared)
  local t = f.toks[i]

  if t.t ~= 'ident' or t.v ~= name or t.s == declared or not f:is(i + 1, '(') then
    return false
  end

  if f:is(i - 1, '.') then
    return f:is(i - 2, 'this')
  end

  -- A type before the name makes it a declaration, an operator or return makes it a call.
  local prev = f.toks[i - 1]

  return prev ~= nil and (prev.t == 'op' or prev.v == 'return')
end

---@param f java-tools.concurrency.File
---@param out table[]
local function self_invocation(f, out)
  for _, ty in ipairs(f:parsed().all_types) do
    local counts = {}

    for _, m in ipairs(ty.methods) do
      counts[m.name] = (counts[m.name] or 0) + 1
    end

    for _, m in ipairs(ty.methods) do
      if async_annotation(m) and counts[m.name] == 1 and not m.modifiers.private and not m.modifiers.static then
        local declared = scanner.offset(f.starts, m.row, m.col)

        for _, i in ipairs(f:positions(m.name)) do
          local caller = calls_own(f, i, m.name, declared) and f:method_of(i)

          -- A caller that is @Async itself already runs on the executor.
          if caller and caller ~= m and not async_annotation(caller) then
            out[#out + 1] = f:problem(
              i,
              i,
              WARN,
              'async-self-invocation',
              (
                '%s() is @Async, but calling it from inside its own class skips the Spring proxy, so it runs on '
                .. 'this thread. Call it from another bean.'
              ):format(m.name)
            )
          end
        end
      end
    end
  end
end

---@param f java-tools.concurrency.File
---@param out table[]
local function return_types(f, out)
  local model = require('java-tools.java.index').is_built(f.root) and require('java-tools.java.index').model(f.root)

  for _, entry in ipairs(f:methods()) do
    local m, ann = entry.method, async_annotation(entry.method)
    local base = m.type and m.type:match('^[%w_.]+'):match('([^.]+)$')

    if
      ann
      and base
      and base ~= 'void'
      and base ~= 'Void'
      and not base:match('Future$')
      and not (model and model.types[base])
    then
      out[#out + 1] = at_annotation(
        ann,
        ERROR,
        'async-return-type',
        (
          '@Async method %s returns %s. Spring only supports void and Future return types, and throws '
          .. 'IllegalArgumentException for others.'
        ):format(m.name, m.type)
      )
    end
  end
end

---@param f java-tools.concurrency.File
---@param out table[]
local function enable_async(f, out)
  local first

  for _, entry in ipairs(f:methods()) do
    first = first or async_annotation(entry.method)
  end

  if not first or not require('java-tools.java.index').is_built(f.root) then
    return
  end

  local facts = async_facts(f.root)

  if not facts.enabled then
    out[#out + 1] = at_annotation(
      first,
      WARN,
      'async-not-enabled',
      'No class in the project has @EnableAsync, so @Async methods run on the caller thread.',
      facts.app and { title = 'Add @EnableAsync to the application class', edits = enable_async_edits(facts.app) }
        or nil
    )
  end
end

---Offers spring.threads.virtual.enabled on the application class.
---@param f java-tools.concurrency.File
---@param out table[]
local function virtual_threads(f, out)
  local project = f.project

  if not f.major or f.major < 21 or not project.uses.web or not project.spring_boot then
    return
  end

  if not require('java-tools.core.version').match(project.spring_boot, '>= 3.2') then
    return
  end

  for _, ty in ipairs(f:parsed().types) do
    local ann = scanner.find(ty.annotations, 'SpringBootApplication')
    local state = ann and settings.read(f.root)

    if state and not state.set then
      out[#out + 1] = at_annotation(
        ann,
        HINT,
        'spring-virtual-threads',
        (
          'Java %d and Spring Boot %s can serve requests, @Async and scheduled tasks on virtual threads (JEP 444): '
          .. 'set spring.threads.virtual.enabled=true.'
        ):format(f.major, project.spring_boot),
        state.target and settings.fix(state.target) or nil
      )
    end
  end
end

---@param f java-tools.concurrency.File
---@return table[]
function M.check(f)
  local out = {}
  local spring = f.project.uses.spring_boot or f.text:find('org.springframework', 1, true)

  if not spring then
    return out
  end

  if f:names().Async then
    proxy_limits(f, out)
    self_invocation(f, out)
    return_types(f, out)
    enable_async(f, out)
  end

  if f:names().SpringBootApplication then
    virtual_threads(f, out)
  end

  return out
end

return M
