---@mod java-tools.tools.new.java.sources Java sources of a new project
---
---@brief [[
---Each library gets a small class named after the module, with a test. Each application
---gets a `Main` that calls the libraries it uses, with a test. A library that uses other
---libraries calls them too, so a run shows the whole chain. Every file starts with the head
---|java-tools.java.imports| writes.
---@brief ]]

local imports = require('java-tools.java.imports')

local M = {}

---The text a library's `greet` returns, worked out here so the tests can say it exactly.
---@param m java-tools.new.Module
---@param who string
---@return string
local function greeting(m, who)
  if #m.deps == 0 then
    return ('Hello, %s (from %s)'):format(who, m.name)
  end

  local parts = vim.tbl_map(function(dep)
    return greeting(dep, who)
  end, m.deps)

  return ('%s -> %s'):format(m.name, table.concat(parts, ' + '))
end

---The text an application's `greeting` returns.
---@param m java-tools.new.Module
---@param who string
---@return string
local function app_greeting(m, who)
  if #m.deps == 0 then
    return ('Hello from %s, %s'):format(m.name, who)
  end

  local parts = { ('Hello from %s'):format(m.name) }

  for _, dep in ipairs(m.deps) do
    table.insert(parts, greeting(dep, who))
  end

  return table.concat(parts, ' | ')
end

---@param name string
---@return string
local function field(name)
  local class = require('java-tools.tools.new.java.model').class_name(name)
  return class:sub(1, 1):lower() .. class:sub(2)
end

---A Java file: the head, then the type's lines.
---@param pkg string
---@param names string[] imports
---@param body string[]
---@return string
local function file(pkg, names, body)
  local lines = imports.header(pkg, names)
  vim.list_extend(lines, body)

  return table.concat(lines, '\n') .. '\n'
end

---The imports of the classes of the libraries a module uses.
---@param m java-tools.new.Module
---@return string[]
local function uses(m)
  return vim.tbl_map(function(dep)
    return dep.pkg .. '.' .. dep.class
  end, m.deps)
end

---Source of a library class.
---@param m java-tools.new.Module
---@return string
local function library(m)
  local body = { ('public final class %s {'):format(m.class), '' }

  for _, dep in ipairs(m.deps) do
    table.insert(body, ('    private final %s %s = new %s();'):format(dep.class, field(dep.name), dep.class))
  end

  if #m.deps > 0 then
    table.insert(body, '')
  end

  local ret

  if #m.deps == 0 then
    ret = ('"Hello, " + name + " (from %s)"'):format(m.name)
  else
    local calls = vim.tbl_map(function(dep)
      return ('%s.greet(name)'):format(field(dep.name))
    end, m.deps)

    local joined = table.concat(calls, ', ')
    ret = ('"%s -> " + %s'):format(m.name, #calls == 1 and joined or ('String.join(" + ", %s)'):format(joined))
  end

  vim.list_extend(body, {
    '    public String greet(String name) {',
    '        return ' .. ret .. ';',
    '    }',
    '}',
  })

  return file(m.pkg, uses(m), body)
end

---Source of an application's main class.
---@param m java-tools.new.Module
---@return string
local function application(m)
  local ret

  if #m.deps == 0 then
    ret = ('"Hello from %s, " + who'):format(m.name)
  else
    local calls = { ('"Hello from %s"'):format(m.name) }

    for _, dep in ipairs(m.deps) do
      table.insert(calls, ('new %s().greet(who)'):format(dep.class))
    end

    ret = ('String.join(" | ", %s)'):format(table.concat(calls, ', '))
  end

  return file(m.pkg, uses(m), {
    'public class Main {',
    '',
    '    public static void main(String[] args) {',
    '        String who = args.length > 0 ? args[0] : "world";',
    '',
    '        System.out.println(greeting(who));',
    '    }',
    '',
    '    static String greeting(String who) {',
    '        return ' .. ret .. ';',
    '    }',
    '}',
  })
end

---Source of the test of a module.
---@param m java-tools.new.Module
---@return string
local function test(m)
  local expect, call, test_name

  if m.kind == 'lib' then
    expect, call, test_name = greeting(m, 'world'), ('new %s().greet("world")'):format(m.class), 'greetsByName'
  else
    expect, call, test_name = app_greeting(m, 'world'), 'Main.greeting("world")', 'greetsTheLibraries'

    if #m.deps == 0 then
      test_name = 'greetsByName'
    end
  end

  return file(m.pkg, { 'org.junit.jupiter.api.Test', 'static org.junit.jupiter.api.Assertions.assertEquals' }, {
    ('class %sTest {'):format(m.class),
    '',
    '    @Test',
    ('    void %s() {'):format(test_name),
    ('        assertEquals("%s", %s);'):format(expect, call),
    '    }',
    '}',
  })
end

---Every Java file of the project, by path from the project folder.
---@param spec java-tools.new.Spec
---@return table<string, string>
function M.files(spec)
  local out = {}

  for _, m in ipairs(spec.modules) do
    local pkg_dir = m.pkg:gsub('%.', '/')
    local root = m.dir == '.' and '' or (m.dir .. '/')

    local main = m.kind == 'lib' and library(m) or application(m)

    out[('%ssrc/main/java/%s/%s.java'):format(root, pkg_dir, m.class)] = main
    out[('%ssrc/test/java/%s/%sTest.java'):format(root, pkg_dir, m.class)] = test(m)
  end

  return out
end

---What a module's `greeting` or `greet` returns for a name, for the README and the specs.
---@param m java-tools.new.Module
---@param who string
---@return string
function M.output(m, who)
  return m.kind == 'lib' and greeting(m, who) or app_greeting(m, who)
end

return M
